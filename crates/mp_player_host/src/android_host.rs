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
use crate::{DEFAULT_SCENE, HOST_FILE, HostSettings, build_app_with_plugin, fallback_scene};

/// Generic player host: renders whatever the scene declares.
pub struct PlayerHost {
    has_audio_focus: bool,
    quit_on_back: bool,
    pub(crate) viewport_mode: crate::ViewportMode,
    pub(crate) app: GameApp,
    pub(crate) shim: EngineShim<AndroidPlatform>,
    pub(crate) renderer_failures: crate::FailureLog,
    pub(crate) renderer: Option<Renderer2D>,
    pub(crate) plugin: Arc<dyn GamePlugin>,
    pub(crate) render_stage: Option<Box<dyn RenderStage>>,
    pub(crate) render_stage_format: Option<mp_render::TextureFormat>,
    pub(crate) textures: BTreeMap<u32, Texture2D>,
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

/// Build the app from the packaged scene, falling back to a built-in scene
/// when the APK ships something the runtime cannot load.
///
/// A shipped player runs with `panic = "abort"`, so an unwrap here would kill
/// the process with no on-screen trace; painting the fallback keeps the device
/// alive and leaves a log line for the reporter.
fn load_app(
    settings: &HostSettings,
    source: Arc<dyn AssetSource>,
    plugin: &dyn GamePlugin,
) -> GameApp {
    let error = match build_app_with_plugin(settings, source.clone(), &settings.scene, plugin) {
        Ok(app) => return app,
        Err(error) => error,
    };
    log::error!("packaged project failed to load: {error}; drawing the built-in fallback scene");
    // `fallback_scene` is static and asset-free, so this build has no I/O that
    // can fail; the `expect` documents an engine bug, not an asset path.
    GameApp::from_scene_with_source_and_plugin(
        fallback_scene(),
        settings.seed,
        source,
        DEFAULT_SCENE,
        plugin,
    )
    .expect("the built-in fallback scene has no asset references and must build")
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
        let mut app = load_app(&settings, source, plugin.as_ref());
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
            app,
            shim: EngineShim::new(AndroidPlatform::new(android.clone())),
            renderer_failures: crate::FailureLog::default(),
            renderer: None,
            plugin,
            render_stage: None,
            render_stage_format: None,
            textures: BTreeMap::new(),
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

    /// Create or rebuild the 2D renderer when the surface format changes.
    pub(crate) fn ensure_renderer(&mut self, renderer: &mut RenderManager) -> bool {
        let Some(format) = renderer.surface_texture_format() else {
            return false;
        };
        let Some(mut backend) = renderer.backend() else {
            return false;
        };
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
    let mut textures = BTreeMap::new();
    for asset in app.atlas_assets() {
        let atlas = Atlas::load_from_source(backend, source.as_ref(), &asset.meta_path)
            .map_err(|error| format!("atlas upload failed: {error}"))?;
        textures.insert(asset.texture_slot_id, atlas.texture);
    }
    for asset in app.font_assets() {
        let font = Font::load_from_source(backend, source.as_ref(), &asset.meta_path)
            .map_err(|error| format!("font upload failed: {error}"))?;
        textures.insert(asset.texture_slot_id, font.texture);
    }
    let mut next = Renderer2D::new(backend, format)
        .map_err(|error| format!("2D pipeline creation failed: {error}"))?;
    for (&slot, texture) in &textures {
        next.register_texture_at(backend, slot, texture.id);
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
            crate::services::drain_platform(&mut self.app, &self.shim);
            crate::services::drain_ads(&mut self.app, self.shim.ads());
        }
        if revision != self.app.scene_revision() || assets != self.app.asset_revision() {
            self.renderer_failures.reset();
            self.renderer = None;
            self.render_stage = None;
            self.render_stage_format = None;
            self.textures.clear();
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
                self.app.apply_storage_reply(reply);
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
