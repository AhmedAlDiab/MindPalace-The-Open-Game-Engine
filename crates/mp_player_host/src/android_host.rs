//! Android `GameActivity` host for JSON-only projects.
//!
//! Presentation only: the deterministic simulation lives in [`GameApp`] loaded
//! from the packaged scene. Back press is reported to Rust and the player moves
//! the task to the background through `UiCommand::ExitToHome`.

use std::collections::BTreeMap;
use std::sync::Arc;

use mp_android::{AndroidApp, AndroidAssetSource, AndroidPlatform, Game};
use mp_core::FixedClock;
use mp_platform::{AssetSource, EngineShim, HapticKind, LifecycleEvent, PlatformEvent, UiCommand};
use mp_render::{FrameStatus, RenderManager};
use mp_render_2d::{Atlas, Font, QuadBatch, QuadInstance, Renderer2D, Texture2D};
use mp_runtime::prelude::AudioHandle;
use mp_runtime::ui::UiTheme;
use mp_runtime::{GameApp, GamePlugin, RenderStage, TouchEvent, TouchPhase, UiTree};
use mp_schema::assets::MsdfFontMeta;

use crate::back::{BackAction, back_action};
use crate::{DEFAULT_SCENE, HOST_FILE, HostSettings, build_app_with_plugin, fallback_scene};

/// Generic player host: renders whatever the scene declares.
pub struct PlayerHost {
    has_audio_focus: bool,
    quit_on_back: bool,
    pub(crate) app: GameApp,
    pub(crate) shim: EngineShim<AndroidPlatform>,
    renderer_failed: bool,
    pub(crate) renderer: Option<Renderer2D>,
    pub(crate) plugin: Arc<dyn GamePlugin>,
    pub(crate) render_stage: Option<Box<dyn RenderStage>>,
    pub(crate) render_stage_format: Option<mp_render::wgpu::TextureFormat>,
    pub(crate) textures: BTreeMap<u32, Texture2D>,
    pub(crate) batch: QuadBatch,
    pub(crate) quads: Vec<QuadInstance>,
    pub(crate) clock: FixedClock,
    /// Authored screen tree, when the scene declares one.
    pub(crate) ui: Option<UiTree>,
    pub(crate) ui_theme: UiTheme,
    /// Cached UI font (meta cloned once at startup; slot resolved per frame).
    pub(crate) ui_font: Option<(MsdfFontMeta, String)>,
    pub(crate) ui_base: QuadBatch,
    pub(crate) ui_scroll: QuadBatch,
    pub(crate) ui_overlay: QuadBatch,
    /// The launch gate writes one key on the first resume.
    pub(crate) storage_probed: bool,
    pub(crate) insets: crate::insets::HostInsets,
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
        let ui = mp_runtime::ui::ui_tree_for(&app);
        let ui_theme = app
            .scene()
            .ui
            .as_ref()
            .and_then(|doc| doc.theme.as_ref())
            .map(UiTheme::from_def)
            .unwrap_or_default();
        let ui_font = app
            .first_font()
            .map(|asset| (asset.meta.clone(), asset.reference.clone()));
        Self {
            // Java reports focus only after Android grants it. Until then,
            // lifecycle resume must keep AAudio paused.
            has_audio_focus: false,
            quit_on_back: settings.quit_on_back,
            app,
            shim: EngineShim::new(AndroidPlatform::new(android.clone())),
            renderer_failed: false,
            renderer: None,
            plugin,
            render_stage: None,
            render_stage_format: None,
            textures: BTreeMap::new(),
            batch: QuadBatch::with_capacity(4096),
            quads: Vec::with_capacity(4096),
            clock: FixedClock::new(),
            ui,
            ui_theme,
            ui_font,
            ui_base: QuadBatch::with_capacity(1024),
            ui_scroll: QuadBatch::with_capacity(1024),
            ui_overlay: QuadBatch::with_capacity(1024),
            storage_probed: false,
            insets: crate::insets::HostInsets::default(),
        }
    }

    /// Create or rebuild the 2D renderer when the surface format changes.
    pub(crate) fn ensure_renderer(&mut self, renderer: &mut RenderManager) -> bool {
        let Some(format) = renderer.surface_format() else {
            return false;
        };
        let Some(gpu) = renderer.gpu() else {
            return false;
        };
        if let Some(current) = self.renderer.as_mut() {
            let ok = current
                .rebuild_for_format(&gpu.device, format)
                .inspect_err(|e| log::error!("format rebuild failed: {e}"))
                .is_ok();
            if ok && self.render_stage_format != Some(format) {
                self.render_stage = None;
                self.render_stage = self.plugin.render_stage(gpu, format);
                self.render_stage_format = Some(format);
            }
            return ok;
        }
        if self.renderer_failed {
            return false;
        }
        self.renderer_failed = true;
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
            let slot = asset.texture_slot_id;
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
            let slot = asset.texture_slot_id;
            textures.insert(slot, font.texture);
        }
        let mut next = match Renderer2D::new(&gpu.device, &gpu.queue, format) {
            Ok(renderer) => renderer,
            Err(error) => {
                log::error!("2D pipeline creation failed: {error}");
                return false;
            }
        };
        for (&slot, texture) in &textures {
            next.register_texture_at(&gpu.device, slot, &texture.view);
        }
        self.renderer_failed = false;
        self.renderer = Some(next);
        self.render_stage = self.plugin.render_stage(gpu, format);
        self.render_stage_format = Some(format);
        self.textures = textures;
        true
    }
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
            self.app.push_host_resumed();
        }
        self.app.set_surface_size(self.insets.surface_size());
        if matches!(event, LifecycleEvent::Pause) {
            self.shim.flush_storage();
        }
        if let LifecycleEvent::InsetsChanged(insets) = event {
            self.insets.set_safe_area(insets);
            self.app
                .set_safe_area(self.insets.canvas_area(self.app.canvas_size()));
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
        if revision != self.app.scene_revision() {
            self.ui = mp_runtime::ui::ui_tree_for(&self.app);
        }
        if revision != self.app.scene_revision() || assets != self.app.asset_revision() {
            self.ui_theme = self
                .app
                .scene()
                .ui
                .as_ref()
                .and_then(|doc| doc.theme.as_ref())
                .map(UiTheme::from_def)
                .unwrap_or_default();
            self.ui_font = self
                .app
                .first_font()
                .map(|asset| (asset.meta.clone(), asset.reference.clone()));
            self.renderer_failed = false;
            self.renderer = None;
            self.render_stage = None;
            self.render_stage_format = None;
            self.textures.clear();
        }
        if let Some(error) = self.app.take_scene_error() {
            log::error!("scene request failed: {error}");
        }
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
        self.renderer_failed = false;
        self.renderer = None;
        self.render_stage = None;
        self.render_stage_format = None;
        self.textures.clear();
    }

    fn canvas_size(&self) -> Option<(u32, u32)> {
        Some(self.app.canvas_size())
    }

    fn push_touch_event(&mut self, event: TouchEvent) {
        if let Some(ui) = &mut self.ui {
            ui.update_world_pins(&self.app);
            if ui.apply_touch(event, self.app.ui_events_mut()) {
                return;
            }
        }
        if event.phase == TouchPhase::Down {
            self.shim.haptics().play(HapticKind::Light);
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
                self.app
                    .set_safe_area(self.insets.canvas_area(self.app.canvas_size()));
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
                match back_action(
                    self.ui.as_ref().is_some_and(UiTree::has_open_modal),
                    self.quit_on_back,
                ) {
                    BackAction::DismissModal => {
                        if let Some(ui) = &mut self.ui {
                            ui.handle_back(self.app.ui_events_mut());
                        }
                        log::info!("back press: modal dismissed");
                    }
                    BackAction::ExitToHome => {
                        self.app.push_back_press();
                        log::info!("back press: moving task to background");
                        self.shim.dispatch(UiCommand::ExitToHome);
                    }
                    BackAction::Finish => {
                        self.app.push_back_press();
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
