//! Android `GameActivity` host for Star Sweeper.
//!
//! The host owns presentation only. Deterministic gameplay remains in
//! [`GameApp`], and baked bytes stream directly from the APK through
//! [`AndroidAssetSource`]. Surface/device lifecycle belongs to `mp_android`.

use std::collections::BTreeMap;
use std::sync::Arc;

use mp_android::{AndroidApp, AndroidAssetSource, AndroidPlatform, Game};
use mp_audio::AudioHandle;
use mp_core::FixedClock;
use mp_platform::{
    AssetSource, AudioFocus, EngineShim, HapticKind, LifecycleEvent, PlatformEvent, SafeAreaInsets,
};
use mp_render::{FrameStatus, RenderManager};
use mp_render_2d::{
    Align, Atlas, CameraView, Font, Justify, QuadBatch, Renderer2D, Texture2D, UINode, UIStyle,
    ViewportRect, compute_layout, fit_viewport,
};
use mp_runtime::{GameApp, GamePlugin, TouchEvent, TouchPhase};
use mp_schema::{TextAlign, TextMsdf, validate_scene};

use crate::StarSweeper;

/// Complete Android game state. GPU textures are created lazily after the first
/// valid surface and retained independently of surface recreation.
pub struct AndroidStarSweeper {
    app: GameApp,
    shim: EngineShim<AndroidPlatform>,
    renderer: Option<Renderer2D>,
    textures: BTreeMap<u32, Texture2D>,
    batch: QuadBatch,
    cmd: mp_render::CommandList,
    quads: Vec<mp_render_2d::QuadInstance>,
    clock: FixedClock,
    hud_dirty: bool,
    /// Android audio focus is held (or ducking, which keeps focus).
    audio_focus_held: bool,
    /// Focus is held but another app asked us to duck.
    ducked: bool,
    /// The launch gate writes one storage key on the first resume.
    storage_probed: bool,
}

impl AndroidStarSweeper {
    /// Load the APK scene, metadata, procedural clips, and fixed systems.
    pub fn new(android: &AndroidApp) -> Self {
        let source = Arc::new(AndroidAssetSource::new(android.asset_manager()));
        let text = source
            .read_string(std::path::Path::new("scenes/game.scene.json"))
            .expect("APK contains scenes/game.scene.json");
        let scene = validate_scene("scenes/game.scene.json", &text)
            .expect("packaged Star Sweeper scene is valid");
        let plugin = StarSweeper;
        let bank = plugin.audio_bank();
        let mut app = GameApp::from_scene_with_source_and_plugin(
            scene,
            42,
            source,
            "scenes/game.scene.json",
            &plugin,
        )
        .expect("packaged Star Sweeper assets load");
        if let Some(bank) = bank {
            match AudioHandle::new(bank) {
                Ok(audio) => app.set_audio(audio),
                Err(error) => log::warn!("audio disabled: {error}"),
            }
        }
        Self {
            app,
            shim: EngineShim::new(AndroidPlatform::new(android.clone())),
            renderer: None,
            textures: BTreeMap::new(),
            batch: QuadBatch::with_capacity(4096),
            cmd: mp_render::CommandList::new(),
            quads: Vec::with_capacity(4096),
            clock: FixedClock::new(),
            hud_dirty: true,
            audio_focus_held: false,
            ducked: false,
            storage_probed: false,
        }
    }

    fn ensure_renderer(&mut self, renderer: &mut RenderManager) -> bool {
        let Some(format) = renderer.surface_texture_format() else {
            return false;
        };
        let Some(mut backend) = renderer.backend() else {
            return false;
        };
        if let Some(current) = self.renderer.as_mut() {
            return current
                .rebuild_for_format(&mut backend, format)
                .inspect_err(|e| log::error!("format rebuild failed: {e}"))
                .is_ok();
        }
        let mut next = match Renderer2D::new(&mut backend, format) {
            Ok(renderer) => renderer,
            Err(error) => {
                log::error!("2D pipeline creation failed: {error}");
                return false;
            }
        };
        let Some(source) = self.app.asset_source().cloned() else {
            next.destroy(&mut backend);
            return false;
        };
        let mut textures = BTreeMap::new();
        for asset in self.app.atlas_assets() {
            let atlas =
                match Atlas::load_from_source(&mut backend, source.as_ref(), &asset.meta_path) {
                    Ok(atlas) => atlas,
                    Err(error) => {
                        log::error!("atlas upload failed: {error}");
                        destroy_partial_renderer(next, textures, &mut backend);
                        return false;
                    }
                };
            let slot = asset.texture_slot_id;
            if let Err(error) = next.register_texture_at(&mut backend, slot, atlas.texture.id) {
                log::error!("atlas bind group failed for slot {slot}: {error}");
                atlas.texture.destroy(&mut backend);
                destroy_partial_renderer(next, textures, &mut backend);
                return false;
            }
            textures.insert(slot, atlas.texture);
        }
        for asset in self.app.font_assets() {
            let font = match Font::load_from_source(&mut backend, source.as_ref(), &asset.meta_path)
            {
                Ok(font) => font,
                Err(error) => {
                    log::error!("font upload failed: {error}");
                    destroy_partial_renderer(next, textures, &mut backend);
                    return false;
                }
            };
            let slot = asset.texture_slot_id;
            if let Err(error) = next.register_texture_at(&mut backend, slot, font.texture.id) {
                log::error!("font bind group failed for slot {slot}: {error}");
                font.texture.destroy(&mut backend);
                destroy_partial_renderer(next, textures, &mut backend);
                return false;
            }
            textures.insert(slot, font.texture);
        }
        self.renderer = Some(next);
        self.textures = textures;
        true
    }

    /// Lay out the HUD with taffy and the current safe area. Physical insets
    /// are scaled into the logical 1080×2400 canvas before layout.
    fn layout_hud(&mut self, physical_size: (u32, u32)) {
        let canvas = self.app.canvas_size();
        let insets = self.app.safe_area();
        let scale_x = canvas.0 as f32 / physical_size.0.max(1) as f32;
        let scale_y = canvas.1 as f32 / physical_size.1.max(1) as f32;
        let logical_insets = SafeAreaInsets::new(
            (insets.left as f32 * scale_x).round() as u32,
            (insets.top as f32 * scale_y).round() as u32,
            (insets.right as f32 * scale_x).round() as u32,
            (insets.bottom as f32 * scale_y).round() as u32,
        );
        let tree = UINode::with_children(
            UIStyle::row()
                .with_padding([28.0, 20.0, 28.0, 20.0])
                .with_align(Align::Start)
                .with_justify(Justify::Start),
            vec![UINode::with_children(
                UIStyle::row()
                    .with_padding([36.0, 24.0, 36.0, 24.0])
                    .with_align(Align::Center)
                    .with_justify(Justify::SpaceBetween)
                    .with_grow(1.0),
                vec![UINode::leaf(560.0, 88.0), UINode::leaf(300.0, 88.0)],
            )],
        );
        let layout = compute_layout(&tree, [canvas.0 as f32, canvas.1 as f32], logical_insets);
        if layout.rects.len() < 4 {
            return;
        }
        self.position_nine_slice("hud_panel", layout.rects[1]);
        self.position_text("score_text", layout.rects[2]);
        self.position_text("hp_text", layout.rects[3]);
        self.hud_dirty = false;
    }

    fn position_nine_slice(&mut self, name: &str, rect: mp_render_2d::UIRect) {
        let Some(entity) = self.app.find_named(name).and_then(|id| self.app.entity(id)) else {
            return;
        };
        let frame = self
            .app
            .world()
            .world()
            .get::<&mp_schema::NineSlice>(entity)
            .ok()
            .and_then(|nine| {
                self.app
                    .atlas_assets()
                    .find(|asset| asset.reference == nine.atlas)
                    .and_then(|asset| asset.meta.frames.get(&nine.frame).copied())
            });
        if let Ok(mut transform) = self
            .app
            .world_mut()
            .world_mut()
            .get::<&mut mp_schema::Transform>(entity)
        {
            let center = rect.center();
            transform.x = center[0];
            transform.y = center[1];
            if let Some(frame) = frame {
                transform.scale_x = rect.width / frame.w.max(1) as f32;
                transform.scale_y = rect.height / frame.h.max(1) as f32;
            }
        }
    }

    fn position_text(&mut self, name: &str, rect: mp_render_2d::UIRect) {
        let Some(entity) = self.app.find_named(name).and_then(|id| self.app.entity(id)) else {
            return;
        };
        let (size, align) = self
            .app
            .world()
            .world()
            .get::<&TextMsdf>(entity)
            .map(|text| (text.size, text.align))
            .unwrap_or((48.0, TextAlign::Left));
        let x = match align {
            TextAlign::Left => rect.x,
            TextAlign::Center => rect.center()[0],
            TextAlign::Right => rect.x + rect.width,
        };
        // Silkscreen's visual center sits about a third of the em size below
        // the baseline anchor; this keeps the glyph block centered in the leaf.
        let y = rect.center()[1] + size * 0.33;
        if let Ok(mut transform) = self
            .app
            .world_mut()
            .world_mut()
            .get::<&mut mp_schema::Transform>(entity)
        {
            transform.x = x;
            transform.y = y;
        }
    }
}

impl Game for AndroidStarSweeper {
    fn on_lifecycle(&mut self, event: LifecycleEvent) {
        match event {
            LifecycleEvent::InsetsChanged(insets) => {
                self.app.set_safe_area(insets);
                self.hud_dirty = true;
            }
            LifecycleEvent::Resume | LifecycleEvent::FocusGained => {
                if matches!(event, LifecycleEvent::Resume) && !self.storage_probed {
                    self.storage_probed = true;
                    log::info!("storage probe: dispatching save+read on first resume");
                    self.shim.storage_save("mp.launch.probe", b"1");
                    self.shim.storage_read("mp.launch.probe");
                }
                // A duck survives a pause/resume; restore the quiet gain so a
                // later focus gain does not accidentally un-duck.
                if self.ducked
                    && let Some(audio) = self.app.audio_mut()
                    && let Err(error) = audio.set_master_gain(0.2)
                {
                    log::warn!("audio duck restore failed: {error}");
                }
            }
            LifecycleEvent::Pause
            | LifecycleEvent::Stop
            | LifecycleEvent::FocusLost
            | LifecycleEvent::Destroy => {
                // No `Up` arrives after a pause or focus loss, so drop any
                // tracked pointer instead of leaving the ship stuck steering
                // or firing bombs on the next touch.
                crate::systems::release_touch_pointers(&mut self.app);
            }
            _ => {}
        }
    }

    fn update(&mut self, delta_seconds: f32) {
        let steps = self.clock.advance(f64::from(delta_seconds));
        for _ in 0..steps {
            self.app.step();
        }
    }

    fn render(&mut self, _renderer: &mut RenderManager) {}

    fn present(&mut self, renderer: &mut RenderManager) -> Option<FrameStatus> {
        if !self.ensure_renderer(renderer) {
            return None;
        }
        if self.hud_dirty {
            self.layout_hud(renderer.size().unwrap_or((1080, 2400)));
        }
        let canvas = self.app.canvas_size();
        let camera: CameraView = self.app.camera_view();
        let viewport: Option<ViewportRect> = renderer.size().map(|(width, height)| {
            fit_viewport(width, height, canvas.0 as f32 / canvas.1.max(1) as f32)
        });
        renderer.set_clear_color(self.app.clear_color());
        self.app.quads_into(&mut self.quads);
        self.batch.clear();
        self.batch.extend(self.quads.iter().copied());
        let mut backend = renderer.backend()?;
        let renderer2d = self.renderer.as_mut().expect("renderer initialized");
        let batch = &mut self.batch;
        let cmd = &mut self.cmd;
        cmd.reset();
        renderer2d.begin_frame();
        cmd.clear_target(
            "m2-clear",
            mp_render::RenderTargetRef::Surface,
            self.app.clear_color(),
        );
        renderer2d.record(
            &mut backend,
            cmd,
            mp_render::RenderTargetRef::Surface,
            canvas,
            camera,
            viewport,
            batch,
        );
        Some(renderer.render_command_list(cmd))
    }

    fn on_device_lost(&mut self) {
        self.renderer = None;
        self.textures.clear();
        self.hud_dirty = true;
    }

    fn canvas_size(&self) -> Option<(u32, u32)> {
        Some(self.app.canvas_size())
    }

    fn push_touch_event(&mut self, event: TouchEvent) {
        // UI-only feedback through the JNI bridge; this never mutates the
        // deterministic simulation.
        if event.phase == TouchPhase::Down {
            self.shim.haptics().play(HapticKind::Light);
        }
        self.app.push_touch_event(event);
    }

    fn on_platform_event(&mut self, event: PlatformEvent) {
        match event {
            PlatformEvent::AudioFocus(focus) => {
                let Some(audio) = self.app.audio_mut() else {
                    return;
                };
                match focus {
                    AudioFocus::Gain => {
                        self.audio_focus_held = true;
                        self.ducked = false;
                        if let Err(error) = audio.set_master_gain(1.0) {
                            log::warn!("audio gain restore failed: {error}");
                        }
                    }
                    AudioFocus::LossTransientCanDuck => {
                        self.audio_focus_held = true;
                        self.ducked = true;
                        if let Err(error) = audio.set_master_gain(0.2) {
                            log::warn!("audio duck failed: {error}");
                        }
                    }
                    AudioFocus::Loss | AudioFocus::LossTransient | AudioFocus::LossPermanent => {
                        self.audio_focus_held = false;
                        self.ducked = false;
                        if let Err(error) = audio.pause() {
                            log::warn!("audio pause on focus loss failed: {error}");
                        }
                    }
                }
            }
            PlatformEvent::StorageEvent(payload) => {
                match mp_platform::decode_reply(&payload) {
                    mp_platform::StorageReply::Value { ref key, ref value }
                        if key == "mp.launch.probe" && value == b"1" =>
                    {
                        log::info!("storage probe ok");
                    }
                    reply if reply.key() == Some("mp.launch.probe") => {
                        // Never swallow a probe failure silently.
                        if matches!(reply, mp_platform::StorageReply::Written { .. }) {
                            log::info!("storage probe: write acknowledged ({reply:?})");
                        } else {
                            log::error!(
                                "storage probe FAILED: unexpected reply {reply:?} raw={}",
                                String::from_utf8_lossy(&payload)
                            );
                        }
                    }
                    _ => {}
                }
            }
            PlatformEvent::BackPress => {
                // Deterministic: Back leaves the game in the background and
                // never finishes the activity.
                log::info!("back press: exiting to home");
                self.shim.dispatch(mp_platform::UiCommand::ExitToHome);
            }
            other => log::info!("[platform-event] {other:?}"),
        }
    }

    fn can_resume_audio(&self) -> bool {
        self.audio_focus_held
    }

    fn audio_mut(&mut self) -> Option<&mut AudioHandle> {
        self.app.audio_mut()
    }
}

fn destroy_partial_renderer(
    next: Renderer2D,
    textures: BTreeMap<u32, Texture2D>,
    backend: &mut dyn mp_render::GpuBackend,
) {
    for tex in textures.into_values() {
        tex.destroy(backend);
    }
    next.destroy(backend);
}
