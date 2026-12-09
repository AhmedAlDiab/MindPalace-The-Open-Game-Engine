//! Android `GameActivity` host for JSON-only projects.
//!
//! Presentation only: the deterministic simulation lives in [`GameApp`] loaded
//! from the packaged scene. Back press is reported to Rust and the player moves
//! the task to the background through `UiCommand::ExitToHome`.

use std::collections::BTreeMap;
use std::sync::Arc;

use mp_android::{AndroidApp, AndroidAssetSource, AndroidPlatform, Game};
use mp_core::{Color, FixedClock};
use mp_platform::SafeAreaInsets;
use mp_platform::{AssetSource, EngineShim, HapticKind, LifecycleEvent, PlatformEvent, UiCommand};
use mp_render::{FrameStatus, RenderManager};
use mp_render_2d::{
    Atlas, CameraView, Font, QuadBatch, QuadInstance, Renderer2D, Texture2D, ViewportRect,
    fit_viewport,
};
use mp_runtime::{GameApp, TouchEvent, TouchPhase, UiTree, WidgetEventSink};

use crate::back::{BackAction, back_action};
use crate::{HOST_FILE, HostSettings, build_app};

/// Generic player host: renders whatever the scene declares.
pub struct PlayerHost {
    app: GameApp,
    shim: EngineShim<AndroidPlatform>,
    renderer: Option<Renderer2D>,
    textures: BTreeMap<u32, Texture2D>,
    batch: QuadBatch,
    quads: Vec<QuadInstance>,
    clock: FixedClock,
    /// Authored screen tree, when the scene declares one.
    ui: Option<UiTree>,
    /// Widget events produced since the last frame.
    ui_events: WidgetEventSink,
    /// The launch gate writes one key on the first resume.
    storage_probed: bool,
}

impl PlayerHost {
    /// Load `mp_host.json` and the packaged scene from the APK.
    pub fn new(android: &AndroidApp) -> Self {
        let source = Arc::new(AndroidAssetSource::new(android.asset_manager()));
        let settings = match source.read_string(std::path::Path::new(HOST_FILE)) {
            Ok(text) => HostSettings::from_json(&text).unwrap_or_else(|error| {
                log::error!("{error}; using defaults");
                HostSettings::default()
            }),
            Err(error) => {
                log::warn!("{HOST_FILE} missing ({error}); using defaults");
                HostSettings::default()
            }
        };
        let app = build_app(&settings, source, &settings.scene)
            .unwrap_or_else(|error| panic!("packaged project failed to load: {error}"));
        let ui = app.scene().ui.as_ref().map(UiTree::from_doc);
        Self {
            app,
            shim: EngineShim::new(AndroidPlatform::new(android.clone())),
            renderer: None,
            textures: BTreeMap::new(),
            batch: QuadBatch::with_capacity(4096),
            quads: Vec::with_capacity(4096),
            clock: FixedClock::new(),
            ui,
            ui_events: WidgetEventSink::new(),
            storage_probed: false,
        }
    }

    /// Create or rebuild the 2D renderer when the surface format changes.
    fn ensure_renderer(&mut self, renderer: &mut RenderManager) -> bool {
        let Some(format) = renderer.surface_format() else {
            return false;
        };
        if self
            .renderer
            .as_ref()
            .is_some_and(|current| current.format() == format)
        {
            return true;
        }
        let Some(gpu) = renderer.gpu() else {
            return false;
        };
        let mut next = match Renderer2D::new(&gpu.device, &gpu.queue, format) {
            Ok(renderer) => renderer,
            Err(error) => {
                log::error!("2D pipeline creation failed: {error}");
                return false;
            }
        };
        let Some(source) = self.app.asset_source().cloned() else {
            return false;
        };
        let mut textures = BTreeMap::new();
        for asset in self.app.atlas_assets() {
            let atlas = match Atlas::load_from_source(
                &gpu.device,
                &gpu.queue,
                source.as_ref(),
                &asset.meta_path,
            ) {
                Ok(atlas) => atlas,
                Err(error) => {
                    log::error!("atlas upload failed: {error}");
                    return false;
                }
            };
            let slot = next.register_texture(&gpu.device, &atlas.texture.view);
            if slot != asset.texture_slot_id {
                log::error!("atlas slot mismatch");
                return false;
            }
            textures.insert(slot, atlas.texture);
        }
        for asset in self.app.font_assets() {
            let font = match Font::load_from_source(
                &gpu.device,
                &gpu.queue,
                source.as_ref(),
                &asset.meta_path,
            ) {
                Ok(font) => font,
                Err(error) => {
                    log::error!("font upload failed: {error}");
                    return false;
                }
            };
            let slot = next.register_texture(&gpu.device, &font.texture.view);
            if slot != asset.texture_slot_id {
                log::error!("font slot mismatch");
                return false;
            }
            textures.insert(slot, font.texture);
        }
        self.renderer = Some(next);
        self.textures = textures;
        true
    }
}

impl Game for PlayerHost {
    fn on_lifecycle(&mut self, event: LifecycleEvent) {
        if let LifecycleEvent::InsetsChanged(insets) = event {
            self.app.set_safe_area(insets);
        }
        if matches!(event, LifecycleEvent::Resume) && !self.storage_probed {
            self.storage_probed = true;
            log::info!("storage probe: dispatching save+read on first resume");
            self.shim.storage_save("mp.launch.probe", b"1");
            self.shim.storage_read("mp.launch.probe");
        }
    }

    fn update(&mut self, delta_seconds: f32) {
        let steps = self.clock.advance(f64::from(delta_seconds));
        for _ in 0..steps {
            self.app.step();
        }
        if let Some(ui) = &mut self.ui {
            ui.step_scroll(delta_seconds);
        }
    }

    fn render(&mut self, _renderer: &mut RenderManager) {}

    fn present(&mut self, renderer: &mut RenderManager) -> Option<FrameStatus> {
        if !self.ensure_renderer(renderer) {
            return None;
        }
        let canvas = self.app.canvas_size();
        if let Some(ui) = &mut self.ui {
            ui.update([canvas.0 as f32, canvas.1 as f32], SafeAreaInsets::ZERO);
        }
        self.ui_events.clear();
        let camera: CameraView = self.app.camera_view();
        let viewport: Option<ViewportRect> = renderer.size().map(|(width, height)| {
            fit_viewport(width, height, canvas.0 as f32 / canvas.1.max(1) as f32)
        });
        let clear = self.app.clear_color_linear();
        renderer.set_clear_color(Color::new(clear[0], clear[1], clear[2], clear[3]));
        self.app.quads_into(&mut self.quads);
        self.batch.clear();
        self.batch.extend(self.quads.iter().copied());
        let renderer2d = self.renderer.as_mut().expect("renderer initialized");
        let batch = &mut self.batch;
        Some(renderer.render_frame_with(|ctx| {
            renderer2d.render(
                ctx.device,
                ctx.queue,
                ctx.encoder,
                ctx.view,
                canvas,
                camera,
                viewport,
                batch,
            );
        }))
    }

    fn canvas_size(&self) -> Option<(u32, u32)> {
        Some(self.app.canvas_size())
    }

    fn push_touch_event(&mut self, event: TouchEvent) {
        if let Some(ui) = &mut self.ui {
            if ui.apply_touch(event, &mut self.ui_events) {
                return;
            }
        }
        if event.phase == TouchPhase::Down {
            self.shim.haptics().play(HapticKind::Light);
        }
        self.app.push_touch_event(event);
    }

    fn on_platform_event(&mut self, event: PlatformEvent) {
        match event {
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
                match back_action(self.ui.as_ref().is_some_and(UiTree::has_open_modal), false) {
                    BackAction::DismissModal => {
                        if let Some(ui) = &mut self.ui {
                            ui.handle_back(&mut self.ui_events);
                            self.ui_events.clear();
                        }
                        log::info!("back press: modal dismissed");
                    }
                    BackAction::ExitToHome => {
                        log::info!("back press: moving task to background");
                        self.shim.dispatch(UiCommand::ExitToHome);
                    }
                    BackAction::Finish => {
                        log::info!("back press: finishing activity");
                        self.shim.dispatch(UiCommand::FinishActivity);
                    }
                }
            }
            other => log::info!("[platform-event] {other:?}"),
        }
    }
}
