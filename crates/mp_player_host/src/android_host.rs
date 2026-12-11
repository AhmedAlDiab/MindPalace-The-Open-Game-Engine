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
use mp_runtime::ui::UiTheme;
use mp_runtime::{GameApp, TouchEvent, TouchPhase, UiTree, WidgetEventSink};
use mp_schema::assets::MsdfFontMeta;

use crate::back::{BackAction, back_action};
use crate::{DEFAULT_SCENE, HOST_FILE, HostSettings, build_app, fallback_scene};

/// Generic player host: renders whatever the scene declares.
pub struct PlayerHost {
    pub(crate) app: GameApp,
    pub(crate) shim: EngineShim<AndroidPlatform>,
    pub(crate) renderer: Option<Renderer2D>,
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
    /// Widget events produced since the last frame.
    pub(crate) ui_events: WidgetEventSink,
    /// The launch gate writes one key on the first resume.
    pub(crate) storage_probed: bool,
}

/// Build the app from the packaged scene, falling back to a built-in scene
/// when the APK ships something the runtime cannot load.
///
/// A shipped player runs with `panic = "abort"`, so an unwrap here would kill
/// the process with no on-screen trace; painting the fallback keeps the device
/// alive and leaves a log line for the reporter.
fn load_app(settings: &HostSettings, source: Arc<dyn AssetSource>) -> GameApp {
    let error = match build_app(settings, source.clone(), &settings.scene) {
        Ok(app) => return app,
        Err(error) => error,
    };
    log::error!("packaged project failed to load: {error}; drawing the built-in fallback scene");
    // `fallback_scene` is static and asset-free, so this build has no I/O that
    // can fail; the `expect` documents an engine bug, not an asset path.
    GameApp::from_scene_with_source(fallback_scene(), settings.seed, source, DEFAULT_SCENE)
        .expect("the built-in fallback scene has no asset references and must build")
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
        let app = load_app(&settings, source);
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
            app,
            shim: EngineShim::new(AndroidPlatform::new(android.clone())),
            renderer: None,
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
            ui_events: WidgetEventSink::new(),
            storage_probed: false,
        }
    }

    /// Create or rebuild the 2D renderer when the surface format changes.
    pub(crate) fn ensure_renderer(&mut self, renderer: &mut RenderManager) -> bool {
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
            ui.step(delta_seconds);
        }
    }

    fn render(&mut self, _renderer: &mut RenderManager) {}

    fn present(&mut self, renderer: &mut RenderManager) -> Option<FrameStatus> {
        crate::ui_present::present_player(self, renderer)
    }

    fn on_device_lost(&mut self) {
        self.renderer = None;
        self.textures.clear();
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
