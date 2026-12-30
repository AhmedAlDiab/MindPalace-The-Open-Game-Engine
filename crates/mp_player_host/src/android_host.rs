//! Android `GameActivity` host for JSON-only projects.
//!
//! Presentation only: the deterministic simulation lives in [`GameApp`] loaded
//! from the packaged scene. Back press is reported to Rust and the player moves
//! the task to the background through `UiCommand::ExitToHome`.

use std::collections::BTreeMap;
use std::sync::Arc;

use mp_android::{AndroidApp, AndroidAssetSource, AndroidPlatform, Game};
use mp_core::FixedClock;
use mp_platform::{AssetSource, EngineShim, LifecycleEvent, PlatformEvent, UiCommand};
use mp_render::{FrameStatus, RenderManager};
use mp_render_2d::{Atlas, Font, QuadBatch, QuadInstance, Renderer2D, Texture2D};
use mp_runtime::prelude::AudioHandle;
use mp_runtime::{GameApp, GamePlugin, RenderStage, TouchEvent, TouchPhase, UiTree};

use crate::back::{BackAction, back_action};
use crate::{DataOnlyPlugin, HOST_FILE, HostSettings, load_app_or_fallback};

/// Generic player host: renders whatever the scene declares.
pub struct PlayerHost {
    has_audio_focus: bool,
    quit_on_back: bool,
    pub(crate) viewport_mode: crate::ViewportMode,
    settings_error: Option<String>,
    pub(crate) app: GameApp,
    pub(crate) shim: EngineShim<AndroidPlatform>,
    pub(crate) renderer_failures: crate::FailureLog,
    pub(crate) renderer: Option<Renderer2D>,
    pub(crate) pending_destroy_renderers: Vec<Renderer2D>,
    pub(crate) plugin: Arc<dyn GamePlugin>,
    pub(crate) render_stage: Option<Box<dyn RenderStage>>,
    pub(crate) render_stage_format: Option<mp_render::TextureFormat>,
    pub(crate) textures: BTreeMap<u32, Texture2D>,
    pub(crate) pending_destroy_textures: Vec<Texture2D>,
    pub(crate) batch: QuadBatch,
    pub(crate) quads: Vec<QuadInstance>,
    pub(crate) clock: FixedClock,
    /// Live authored UI and any scene-local badges.
    pub(crate) ui: Option<UiTree>,
    pub(crate) ui_base: QuadBatch,
    pub(crate) ui_scroll: QuadBatch,
    pub(crate) ui_overlay: QuadBatch,
    /// The launch gate writes one key on the first resume.
    pub(crate) storage_probed: bool,
    pub(crate) insets: crate::insets::HostInsets,
    pub(crate) screenshot_write_tx: std::sync::mpsc::Sender<crate::screenshot::ScreenshotWriteDone>,
    pub(crate) screenshot_write_rx:
        std::sync::mpsc::Receiver<crate::screenshot::ScreenshotWriteDone>,
    pub(crate) screenshot_writes_in_flight: usize,
}

impl PlayerHost {
    /// Load `mp_host.json` and the packaged scene from the APK.
    pub fn new(android: &AndroidApp) -> Self {
        struct DataOnly;
        impl GamePlugin for DataOnly {
            fn register(&self, _: &mut GameApp) {}
        }
        Self::new_with_plugin(android, Arc::new(DataOnly))
    }

    /// Register game code before loading entities and install its audio bank once.
    pub fn new_with_plugin(android: &AndroidApp, plugin: Arc<dyn GamePlugin>) -> Self {
        let source = Arc::new(AndroidAssetSource::new(android.asset_manager()));
        let (settings, settings_error) = match source.read_string(std::path::Path::new(HOST_FILE)) {
            Ok(text) => match HostSettings::from_json(&text) {
                Ok(parsed) => (parsed, None),
                Err(error) => {
                    log::error!("{error}; refusing to boot with defaults");
                    (HostSettings::default(), Some(error))
                }
            },
            Err(error) => {
                log::warn!("{HOST_FILE} missing ({error}); using defaults");
                (HostSettings::default(), None)
            }
        };
        let (mut app, used_fallback) = if settings_error.is_some() {
            (
                GameApp::from_scene_with_source_and_plugin(
                    crate::fallback_scene(),
                    settings.seed,
                    source.clone(),
                    crate::DEFAULT_SCENE,
                    &DataOnlyPlugin,
                )
                .expect("the built-in fallback scene has no asset references and must build"),
                true,
            )
        } else {
            load_app_or_fallback(&settings, source, plugin.as_ref())
        };
        let plugin: Arc<dyn GamePlugin> = if used_fallback {
            Arc::new(DataOnlyPlugin)
        } else {
            plugin
        };
        if let Err(error) = crate::audio::install_audio(&mut app, plugin.as_ref(), |bank| {
            AudioHandle::new(bank).map_err(|error| error.to_string())
        }) {
            log::error!("audio initialization failed: {error}");
        }
        let (screenshot_write_tx, screenshot_write_rx) = std::sync::mpsc::channel();
        Self {
            // Java reports focus only after Android grants it. Until then,
            // lifecycle resume must keep AAudio paused.
            has_audio_focus: false,
            quit_on_back: settings.quit_on_back,
            viewport_mode: settings.viewport_mode,
            settings_error,
            app,
            shim: EngineShim::new(AndroidPlatform::new(android.clone())),
            renderer_failures: crate::FailureLog::default(),
            renderer: None,
            pending_destroy_renderers: Vec::new(),
            plugin,
            render_stage: None,
            render_stage_format: None,
            textures: BTreeMap::new(),
            pending_destroy_textures: Vec::new(),
            batch: QuadBatch::with_capacity(4096),
            quads: Vec::with_capacity(4096),
            clock: FixedClock::new(),
            ui: None,
            ui_base: QuadBatch::with_capacity(1024),
            ui_scroll: QuadBatch::with_capacity(1024),
            ui_overlay: QuadBatch::with_capacity(1024),
            storage_probed: false,
            insets: crate::insets::HostInsets::default(),
            screenshot_write_tx,
            screenshot_write_rx,
            screenshot_writes_in_flight: 0,
        }
    }

    /// Returns the `mp_host.json` parse/validation error if the packaged file was malformed.
    pub fn settings_error(&self) -> Option<&str> {
        self.settings_error.as_deref()
    }

    /// Create or rebuild the 2D renderer when the surface format changes.
    pub(crate) fn ensure_renderer(&mut self, renderer: &mut RenderManager) -> bool {
        let Some(format) = renderer.surface_texture_format() else {
            return false;
        };
        let Some(mut backend) = renderer.backend() else {
            return false;
        };
        if !self.pending_destroy_textures.is_empty() {
            for tex in self.pending_destroy_textures.drain(..) {
                tex.destroy(&mut backend);
            }
        }
        if !self.pending_destroy_renderers.is_empty() {
            for old_renderer in self.pending_destroy_renderers.drain(..) {
                old_renderer.destroy(&mut backend);
            }
        }
        if let Some(current) = self.renderer.as_mut() {
            if let Err(error) = current.rebuild_for_format(&mut backend, format) {
                if self.renderer_failures.should_log() {
                    log::error!("format rebuild failed: {error}");
                }
                return false;
            }
            self.renderer_failures.reset();
            if self.render_stage_format != Some(format) {
                self.render_stage = None;
                self.render_stage = self.plugin.render_stage(&mut backend, format);
                self.render_stage_format = Some(format);
            }
            return true;
        }
        match build_renderer(&self.app, &mut backend, format) {
            Ok((next, textures)) => {
                self.renderer_failures.reset();
                self.renderer = Some(next);
                self.render_stage = self.plugin.render_stage(&mut backend, format);
                self.render_stage_format = Some(format);
                self.textures = textures;
                true
            }
            Err(error) => {
                if self.renderer_failures.should_log() {
                    log::error!("{error}");
                }
                false
            }
        }
    }
}

fn build_renderer(
    app: &GameApp,
    backend: &mut mp_render::WgpuBackend,
    format: mp_render::TextureFormat,
) -> Result<(Renderer2D, BTreeMap<u32, Texture2D>), String> {
    let source = app
        .asset_source()
        .cloned()
        .ok_or_else(|| "asset source unavailable".to_owned())?;
    let mut textures: BTreeMap<u32, Texture2D> = BTreeMap::new();
    for asset in app.atlas_assets() {
        let atlas = match Atlas::load_from_source(backend, source.as_ref(), &asset.meta_path) {
            Ok(atlas) => atlas,
            Err(error) => {
                for tex in textures.into_values() {
                    tex.destroy(backend);
                }
                return Err(format!("atlas upload failed: {error}"));
            }
        };
        textures.insert(asset.texture_slot_id, atlas.texture);
    }
    for asset in app.font_assets() {
        let font = match Font::load_from_source(backend, source.as_ref(), &asset.meta_path) {
            Ok(font) => font,
            Err(error) => {
                for tex in textures.into_values() {
                    tex.destroy(backend);
                }
                return Err(format!("font upload failed: {error}"));
            }
        };
        textures.insert(asset.texture_slot_id, font.texture);
    }
    let mut next = match Renderer2D::new(backend, format) {
        Ok(next) => next,
        Err(error) => {
            for tex in textures.into_values() {
                tex.destroy(backend);
            }
            return Err(format!("2D pipeline creation failed: {error}"));
        }
    };
    for (&slot, texture) in &textures {
        if let Err(error) = next.register_texture_at(backend, slot, texture.id) {
            next.destroy(backend);
            for tex in textures.into_values() {
                tex.destroy(backend);
            }
            return Err(format!("texture slot {slot} bind group failed: {error}"));
        }
    }
    Ok((next, textures))
}

impl Game for PlayerHost {
    fn can_resume_audio(&self) -> bool {
        self.has_audio_focus
    }
    fn audio_mut(&mut self) -> Option<&mut AudioHandle> {
        self.app.audio_mut()
    }
    fn on_lifecycle(&mut self, event: LifecycleEvent) {
        if matches!(event, LifecycleEvent::Resume) {
            self.renderer_failures.reset();
            self.app.push_host_resumed();
        }
        self.app.set_surface_size(self.insets.surface_size());
        if matches!(
            event,
            LifecycleEvent::Pause | LifecycleEvent::Stop | LifecycleEvent::Destroy
        ) {
            self.plugin.on_lifecycle(&mut self.app, event);
            crate::services::drain_platform(&mut self.app, &self.shim);
            self.shim.flush_storage();
        }
        if let LifecycleEvent::InsetsChanged(insets) = event {
            self.insets.set_safe_area(insets);
            self.app.set_safe_area(
                self.insets
                    .canvas_area_for(self.viewport_mode, self.app.canvas_size()),
            );
        }
        if matches!(event, LifecycleEvent::Resume) && !self.storage_probed {
            self.storage_probed = true;
            log::info!("storage probe: dispatching save+read on first resume");
            self.shim.storage_save("mp.launch.probe", b"1");
            self.shim.storage_read("mp.launch.probe");
        }
    }

    fn update(&mut self, delta_seconds: f32) {
        crate::services::drain_ads(&mut self.app, self.shim.ads());
        let revision = self.app.scene_revision();
        let assets = self.app.asset_revision();
        let steps = self.clock.advance(f64::from(delta_seconds));
        for _ in 0..steps {
            self.app.step();
            self.app.emit_runtime_hook_logs();
            crate::services::drain_platform(&mut self.app, &self.shim);
            crate::services::drain_ads(&mut self.app, self.shim.ads());
        }
        if revision != self.app.scene_revision() || assets != self.app.asset_revision() {
            self.renderer_failures.reset();
            if let Some(old_renderer) = self.renderer.take() {
                self.pending_destroy_renderers.push(old_renderer);
            }
            self.render_stage = None;
            self.render_stage_format = None;
            let old = std::mem::take(&mut self.textures);
            self.pending_destroy_textures.extend(old.into_values());
        }
        if let Some(error) = self.app.take_scene_error() {
            log::error!("scene request failed: {error}");
        }
        self.app.sync_ui(&mut self.ui);
        if let Some(ui) = &mut self.ui {
            ui.step(delta_seconds);
        }
    }

    fn render(&mut self, _renderer: &mut RenderManager) {}

    fn present(&mut self, renderer: &mut RenderManager) -> Option<FrameStatus> {
        let status = crate::ui_present::present_player(self, renderer);
        crate::screenshot::pump_screenshot(self, renderer);
        status
    }

    fn on_device_lost(&mut self) {
        self.renderer_failures.reset();
        self.renderer = None;
        self.pending_destroy_renderers.clear();
        self.pending_destroy_textures.clear();
        self.render_stage = None;
        self.render_stage_format = None;
        self.textures.clear();
    }

    fn canvas_size(&self) -> Option<(u32, u32)> {
        Some(self.app.canvas_size())
    }

    fn viewport_mode(&self) -> crate::ViewportMode {
        self.viewport_mode
    }

    fn push_touch_event(&mut self, event: TouchEvent) {
        self.app.sync_ui(&mut self.ui);
        if let Some(ui) = &mut self.ui {
            // Insets can change between the last surface presentation and input.
            let (w, h) = self.app.canvas_size();
            ui.update([w as f32, h as f32], self.app.safe_area());
            ui.update_world_pins(&self.app);
            if ui.apply_touch(event, self.app.ui_events_mut()) {
                return;
            }
        }
        if event.phase == TouchPhase::Down {
            let _ = self.app.trigger_haptic(mp_platform::HapticKind::Light);
        }
        self.app.push_touch_event(event);
    }

    fn on_platform_event(&mut self, event: PlatformEvent) {
        crate::services::deliver_ad_event(&mut self.app, &event);
        crate::services::deliver_service_event(&mut self.app, &event);
        match event {
            PlatformEvent::BannerEvent(payload) => {
                let reply = mp_platform::decode_banner_reply(&payload);
                self.insets.apply_banner(&reply);
                self.app.set_safe_area(
                    self.insets
                        .canvas_area_for(self.viewport_mode, self.app.canvas_size()),
                );
            }
            PlatformEvent::StorageEvent(payload) => {
                let reply = mp_platform::decode_reply(&payload);
                match &reply {
                    mp_platform::StorageReply::Value { key, value }
                        if key == crate::services::LAUNCH_PROBE_KEY && value == b"1" =>
                    {
                        log::info!("storage probe ok");
                        self.shim.storage_delete(crate::services::LAUNCH_PROBE_KEY);
                    }
                    mp_platform::StorageReply::Deleted { key }
                        if key == crate::services::LAUNCH_PROBE_KEY =>
                    {
                        log::debug!("storage probe: cleanup acknowledged");
                    }
                    reply if reply.key() == Some(crate::services::LAUNCH_PROBE_KEY) => {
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
                self.app
                    .apply_storage_reply(crate::services::strip_launch_probe_key(reply));
            }
            PlatformEvent::ScreenshotResult(payload) => {
                self.app
                    .apply_screenshot_reply(mp_runtime::ScreenshotReply::from_wire_json(&payload));
            }
            PlatformEvent::AudioFocus(focus) => {
                let gain = crate::audio::focus_gain(focus);
                self.has_audio_focus = gain.is_some();
                // The host pump resumes only when lifecycle and surface also permit it.
                if let Some(audio) = self.app.audio_mut() {
                    let result = match gain {
                        Some(g) => audio.set_master_gain(g),
                        None => audio.pause(),
                    };
                    if let Err(error) = result {
                        log::warn!("audio focus change failed: {error}");
                    }
                }
            }
            PlatformEvent::BackPress => {
                self.app.sync_ui(&mut self.ui);
                if self.ui.as_ref().is_some_and(UiTree::has_open_modal) {
                    if let Some(ui) = &mut self.ui {
                        ui.handle_back(self.app.ui_events_mut());
                    }
                    log::info!("back press: modal dismissed");
                    return;
                }
                self.app.push_back_press();
                if self.plugin.on_back_press(&mut self.app) || !self.app.back_pressed() {
                    log::info!("back press: consumed by game");
                    return;
                }
                match back_action(false, self.quit_on_back) {
                    BackAction::DismissModal => unreachable!("handled above"),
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
            PlatformEvent::AdEvent(_)
            | PlatformEvent::ConsentEvent(_)
            | PlatformEvent::PurchaseResult(_)
            | PlatformEvent::AuthResult(_)
            | PlatformEvent::OpResult(_)
            | PlatformEvent::ClipboardResult(_)
            | PlatformEvent::ImeEvent(_) => {}
            other => log::info!("[platform-event] {other:?}"),
        }
    }
}
