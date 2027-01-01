//! Desktop preview window.
//!
//! The preview is a thin shell around [`mp_runtime::GameApp`] and
//! [`mp_render::RenderManager`]: it owns the window, converts pointer position
//! from physical pixels into canvas coordinates, steps the simulation on a
//! fixed 60 Hz accumulator and draws the SDF batch. Nothing game-specific lives
//! here, so the preview always shows exactly what `mp snap` renders.
//!
//! `--shader path.wgsl` enables shader hot reload. Saving the scene file is
//! always watched, so editing `scenes/main.scene.json` updates the live window.
//! Saves wake the event loop through an [`EventLoopProxy`] even when the window
//! is unfocused; the normal loop also keeps redrawing at 60 Hz.
//!
//! Primary types: [`run`], [`PreviewOptions`], and [`OverlayFlags`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

mod hot_reload;
mod input;
pub mod keyboard;
mod material_draw;
pub mod overlay;
mod pointer_lock;
mod preview_loop;
mod preview_textures;
pub mod screenshot;
pub mod storage;
mod storage_pump;
pub mod storage_service;
pub use storage_service::DesktopStorageService;
mod ui_preview;

use overlay::push_overlay_quads;
pub use overlay::{FrameTimeline, OverlayFlags};

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use mp_audio::{AudioHandle, ClipBank};
use mp_core::{Aabb2d, Color, FixedClock};
use mp_platform::{AssetSource, SafeAreaInsets};
use mp_render::{FrameStatus, RenderManager};
use mp_render_2d::{
    CameraView, DEFAULT_QUAD_SHADER, QuadBatch, QuadInstance, Renderer2D, ViewportRect,
    fit_viewport, phone_viewport,
};
use mp_runtime::{GameApp, GamePlugin, InputEvent, InputScript, MemoryStorage};

use crate::preview_loop::{PreviewCadence, pump_ime};
use crate::preview_textures::{PreviewTextures, revisions, upload_preview_textures};
use crate::storage_pump::{close_storage_turn, pump_storage};
use crate::ui_preview::UiPreview;
use mp_schema::Scene;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::hot_reload::{HotReload, ReloadEvent};
use crate::input::{PointerState, TouchEvent, TouchPhase};

/// Wake-up signal sent from the filesystem watcher thread.
#[derive(Clone, Copy, Debug)]
pub enum UserEvent {
    /// Reload variant.
    Reload,
}

/// Why the preview could not run.
#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    #[error("event loop failed: {0}")]
    /// Event loop variant.
    EventLoop(String),
    #[error("window creation failed: {0}")]
    /// Window variant.
    Window(String),
    #[error("could not read shader {}: {source}", path.display())]
    /// Shader variant.
    Shader {
        /// Path.
        path: PathBuf,
        /// Source.
        source: std::io::Error,
    },
    #[error("could not record input: {0}")]
    /// Record variant.
    Record(String),
    #[error("scene build failed: {0}")]
    /// Scene variant.
    Scene(String),
    #[error("preview startup failed: {0}")]
    /// Startup variant.
    Startup(String),
    #[error("renderer failed: {0}")]
    /// Render variant.
    Render(#[from] mp_render::RenderError),
}

/// Options for [`run`].
#[derive(Clone)]
pub struct PreviewOptions {
    /// Title.
    pub title: String,
    /// Initial logical window size; independent of the scene canvas.
    pub initial_window_size: (u32, u32),
    /// Scene.
    pub scene: Scene,
    /// Deterministic seed used to construct the preview world.
    pub seed: u64,
    /// Optional pinned UTC date; `None` preserves the live desktop date.
    pub date: Option<mp_runtime::calendar::UtcDate>,
    /// Write replayable gameplay input when the preview closes.
    pub record_out: Option<PathBuf>,
    /// Scene file on disk. Its parent directory is watched for hot reload.
    pub scene_path: PathBuf,
    /// Whether phone frame is enabled.
    pub phone_frame: bool,
    /// Optional WGSL file that is loaded and watched for hot reload.
    pub shader_path: Option<PathBuf>,
    /// Compiled game plugin, if this preview is running a Rust game.
    pub plugin: Option<Arc<dyn GamePlugin>>,
    /// Baked byte source. Filesystem paths are used by the host preview.
    pub asset_source: Option<Arc<dyn AssetSource>>,
    /// Optional clips for interactive playback. Headless tools never pass this.
    pub audio_bank: Option<Arc<ClipBank>>,
    /// Additional directories whose raw/JSON asset edits trigger re-upload.
    pub asset_dirs: Vec<PathBuf>,
    /// Directories containing hot-reloadable WGSL files.
    pub shader_dirs: Vec<PathBuf>,
    /// Directories containing hot-reloadable `.luau` scripts.
    pub script_dirs: Vec<PathBuf>,
    /// Optional callback invoked when a `.luau` file changes during preview.
    /// Defaults to calling `GameApp::reload_script`.
    pub on_script_reload: Option<ScriptReloadCallback>,
    /// Debug overlays enabled at start. F1–F4 toggle them at runtime.
    pub overlays: OverlayFlags,
    /// Optional PNG writer callback (falls back to zero-dep stored-DEFLATE PNG).
    pub screenshot_writer: Option<screenshot::PngWriter>,
}

/// Callback invoked by the desktop hot-reload loop when a `.luau` script changes.
pub type ScriptReloadCallback =
    Arc<dyn Fn(&mut GameApp, &Path, &str) -> Result<(), String> + Send + Sync>;

/// Open the preview window and block until it is closed.
pub fn run(options: PreviewOptions) -> Result<(), DesktopError> {
    if let Some(path) = options.record_out.as_deref() {
        validate_record_output(path)?;
    }
    let initial_shader = options
        .shader_path
        .as_deref()
        .map(load_shader)
        .transpose()?;
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|error| DesktopError::EventLoop(error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = PreviewApp {
        startup_error: None,
        options,
        initial_shader,
        state: None,
        proxy: event_loop.create_proxy(),
    };
    let result = event_loop
        .run_app(&mut app)
        .map_err(|error| DesktopError::EventLoop(error.to_string()));
    if let Some(error) = app.startup_error {
        return Err(error);
    }
    if result.is_ok()
        && app.state.is_some()
        && let Some(path) = app.options.record_out.as_deref()
    {
        let events = app
            .state
            .as_ref()
            .map(|state| state.recorded_events.as_slice())
            .unwrap_or_default();
        let script = InputScript {
            events: events.to_vec(),
            seed: Some(app.options.seed),
            date: app.options.date.map(mp_runtime::calendar::format_utc_date),
            insets: app.state.as_ref().map(|state| state.app.safe_area()),
            ..InputScript::default()
        };
        let text = script
            .to_json_pretty()
            .map_err(|error| DesktopError::Record(error.to_string()))?;
        std::fs::write(path, text)
            .map_err(|error| DesktopError::Record(format!("{}: {error}", path.display())))?;
        println!(
            "recorded {} input events to {}",
            events.len(),
            path.display()
        );
    }
    result
}

/// Check the recording destination before a preview window or GPU is created.
pub fn validate_record_output(path: &Path) -> Result<(), DesktopError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let metadata = std::fs::metadata(parent).map_err(|error| {
        DesktopError::Record(format!(
            "parent {} is unavailable: {error}",
            parent.display()
        ))
    })?;
    if !metadata.is_dir() {
        return Err(DesktopError::Record(format!(
            "parent {} is not a directory",
            parent.display()
        )));
    }
    if let Ok(metadata) = std::fs::metadata(path) {
        if !metadata.is_file() {
            return Err(DesktopError::Record(format!(
                "output {} is not a file",
                path.display()
            )));
        }
        std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .map_err(|error| DesktopError::Record(format!("{}: {error}", path.display())))?;
        return Ok(());
    }

    static PROBE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let probe_id = PROBE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let probe = parent.join(format!(
        ".mp-record-probe-{}-{probe_id}",
        std::process::id()
    ));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|error| {
            DesktopError::Record(format!(
                "parent {} is not writable: {error}",
                parent.display()
            ))
        })?;
    drop(file);
    std::fs::remove_file(&probe).map_err(|error| {
        DesktopError::Record(format!(
            "could not remove write probe {}: {error}",
            probe.display()
        ))
    })?;
    Ok(())
}

struct PreviewState {
    persistent_storage: DesktopStorageService,
    closing_turns: Option<u8>,
    close_storage_failure: Option<mp_platform::storage::StorageReply>,
    window: Arc<Window>,
    renderer: RenderManager,
    graphics: Option<PreviewGraphics>,
    batch: QuadBatch,
    /// Debug overlays are submitted after the UI overlay so they stay on top.
    debug_overlay_batch: QuadBatch,
    quads: Vec<QuadInstance>,
    app: GameApp,
    clock: FixedClock,
    last_frame: Instant,
    cadence: PreviewCadence,
    pointer: PointerState,
    pointer_lock: pointer_lock::DesktopPointerLock,
    /// True only while pointer `0` has an active drag that began inside the viewport.
    active_viewport_drag: bool,
    phone_frame: bool,
    canvas: (u32, u32),
    camera: CameraView,
    viewport: Option<ViewportRect>,
    clear: Color,
    hot_reload: Option<HotReload>,
    /// Declarative M1 scenes still use `apply_pointer` for drag previews.
    /// Compiled plugins own steering through typed touch events only.
    declarative_pointer: bool,
    /// Enabled debug overlays.
    overlays: OverlayFlags,
    screenshot_writer: Option<screenshot::PngWriter>,
    on_script_reload: Option<ScriptReloadCallback>,
    /// Pauses the fixed-step loop; rendering and input keep running.
    paused: bool,
    /// Advance exactly one tick on the next frame.
    step_once: bool,
    /// Recent frame times in milliseconds.
    timeline: FrameTimeline,
    /// Collision boxes rebuilt from the scene on load and reload.
    collisions: Vec<Aabb2d>,
    /// Styled authored UI (tree, theme, font, pass batches).
    ui_preview: UiPreview,
    /// Replay events waiting to be assigned to the next simulation tick.
    record_pending: Vec<mp_runtime::TouchEvent>,
    /// Input events captured at their actual simulation tick.
    recorded_events: Vec<InputEvent>,
    /// Optional compiled plugin providing custom [`RenderStage`] passes.
    plugin: Option<Arc<dyn GamePlugin>>,
    recording_enabled: bool,
}

impl PreviewState {
    fn textures_current(&self) -> bool {
        self.graphics
            .as_ref()
            .is_some_and(|graphics| graphics.textures.matches(&self.app))
    }

    fn refresh_textures(&mut self) -> Result<(), String> {
        let mut backend = self.renderer.backend().ok_or("GPU unavailable")?;
        let graphics = self
            .graphics
            .as_mut()
            .ok_or("preview graphics unavailable")?;
        let next = upload_preview_textures(
            &self.app,
            &mut graphics.renderer2d,
            &mut backend,
            Some(&graphics.textures),
        )?;
        let old = std::mem::replace(&mut graphics.textures, next);
        old.destroy(&mut backend);
        Ok(())
    }
}

struct PreviewGraphics {
    renderer2d: Renderer2D,
    /// Owning texture handles; slot ids match `GameApp` metadata.
    textures: PreviewTextures,
    /// Compiled custom `Material2d` pipelines keyed by normalized shader path.
    materials: mp_render_2d::Material2dCache,
    /// Optional plugin-provided render stage (e.g. 3D pass) run before 2D/UI.
    render_stage: Option<Box<dyn mp_runtime::RenderStage>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PreviewResumePlan {
    Ready,
    RebuildGraphics,
    RecreateSurfaceAndGraphics,
}

fn preview_resume_plan(surface_available: bool, graphics_available: bool) -> PreviewResumePlan {
    match (surface_available, graphics_available) {
        (false, _) => PreviewResumePlan::RecreateSurfaceAndGraphics,
        (true, false) => PreviewResumePlan::RebuildGraphics,
        (true, true) => PreviewResumePlan::Ready,
    }
}

fn apply_initial_shader(
    renderer: &mut Renderer2D,
    backend: &mut mp_render::WgpuBackend,
    shader: Option<&str>,
) -> Result<(), String> {
    if let Some(source) = shader.filter(|source| *source != DEFAULT_QUAD_SHADER)
        && !renderer.set_shader(backend, source)
    {
        return Err("preview WGSL shader rejected".to_owned());
    }
    Ok(())
}

impl PreviewGraphics {
    fn destroy(self, backend: &mut dyn mp_render::GpuBackend) {
        self.renderer2d.destroy(backend);
        self.materials.destroy(backend);
        self.textures.destroy(backend);
    }

    fn new(
        app: &GameApp,
        renderer: &RenderManager,
        shader: Option<&str>,
        previous: Option<&PreviewTextures>,
        plugin: Option<&dyn GamePlugin>,
    ) -> Result<Self, String> {
        let format = renderer
            .surface_texture_format()
            .ok_or("surface format unavailable")?;
        let mut backend = renderer.backend().ok_or("GPU backend unavailable")?;
        let mut renderer2d = Renderer2D::new(&mut backend, format)
            .map_err(|error| format!("2D pipeline creation failed: {error}"))?;
        if let Err(error) = apply_initial_shader(&mut renderer2d, &mut backend, shader) {
            renderer2d.destroy(&mut backend);
            return Err(error);
        }
        let textures = match upload_preview_textures(app, &mut renderer2d, &mut backend, previous) {
            Ok(textures) => textures,
            Err(error) => {
                renderer2d.destroy(&mut backend);
                return Err(error);
            }
        };
        let mut materials = mp_render_2d::Material2dCache::new(format);
        for key in app.material_shader_refs() {
            if let Ok(bytes) = app.load_data_bytes(&key)
                && let Ok(src) = std::str::from_utf8(&bytes)
                && let Err(err) = materials.load_or_reload(&mut backend, &key, src)
            {
                eprintln!("[material] failed to compile `{key}`: {err}");
            }
        }
        let render_stage = plugin.and_then(|p| p.render_stage(&mut backend, format));
        Ok(Self {
            renderer2d,
            textures,
            materials,
            render_stage,
        })
    }
}

struct PreviewApp {
    startup_error: Option<DesktopError>,
    options: PreviewOptions,
    initial_shader: Option<String>,
    state: Option<PreviewState>,
    proxy: EventLoopProxy<UserEvent>,
}

fn viewport_for(phone_frame: bool, width: u32, height: u32, canvas: (u32, u32)) -> ViewportRect {
    if phone_frame {
        phone_viewport(width, height)
    } else {
        fit_viewport(width, height, canvas.0 as f32 / canvas.1.max(1) as f32)
    }
}

fn canvas_position(
    phone_frame: bool,
    position: PhysicalPosition<f64>,
    width: u32,
    height: u32,
    canvas: (u32, u32),
) -> (f32, f32) {
    let rect = viewport_for(phone_frame, width, height, canvas);
    let x = (position.x - f64::from(rect.x)) / f64::from(rect.width.max(1.0));
    let y = (position.y - f64::from(rect.y)) / f64::from(rect.height.max(1.0));
    ((x as f32) * canvas.0 as f32, (y as f32) * canvas.1 as f32)
}

/// Map a pointer sample into canvas space, dropping `Down` presses that land
/// outside the canvas (e.g. on the phone-frame letterbox) and clamping drags.
fn resolve_canvas_point(
    canvas: (u32, u32),
    x: f32,
    y: f32,
    phase: TouchPhase,
) -> Option<(f32, f32)> {
    let (w, h) = (canvas.0 as f32, canvas.1 as f32);
    if x >= 0.0 && x <= w && y >= 0.0 && y <= h {
        return Some((x, y));
    }
    if phase == TouchPhase::Down {
        return None;
    }
    Some((x.clamp(0.0, w), y.clamp(0.0, h)))
}

/// Default portrait insets used to fake a notched phone in `--phone-frame`
/// when the desktop host reports no real safe area.
fn phone_frame_insets(current: SafeAreaInsets) -> SafeAreaInsets {
    if current == SafeAreaInsets::ZERO {
        SafeAreaInsets::new(0, 48, 0, 34)
    } else {
        current
    }
}

impl ApplicationHandler<UserEvent> for PreviewApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(state) = self.state.as_mut() {
            if state.renderer.device_lost()
                && !recover_preview_device(state, event_loop, &mut self.startup_error)
            {
                return;
            }
            if let Err(error) = restore_preview_on_resume(state) {
                eprintln!("preview resume recovery failed: {error}");
                self.startup_error = Some(DesktopError::Startup(error.to_string()));
                event_loop.exit();
                return;
            }
            if let Some(audio) = state.app.audio_mut() {
                let _ = audio.resume();
            }
            state.last_frame = Instant::now();
            state.cadence = PreviewCadence::new(state.last_frame);
            state.window.request_redraw();
            return;
        }

        let persistent_storage =
            DesktopStorageService::new(storage::FileStorage::for_project(&self.options.scene_path));
        let initial_storage = match MemoryStorage::from_backend(persistent_storage.file_storage()) {
            Ok(storage) => storage,
            Err(error) => {
                self.startup_error = Some(DesktopError::Startup(error.to_string()));
                event_loop.exit();
                return;
            }
        };

        let attributes = Window::default_attributes()
            .with_title(self.options.title.clone())
            .with_inner_size(LogicalSize::new(
                self.options.initial_window_size.0,
                self.options.initial_window_size.1,
            ))
            .with_min_inner_size(LogicalSize::new(
                self.options.initial_window_size.0.min(180),
                self.options.initial_window_size.1.min(320),
            ));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                eprintln!("window creation failed: {error}");
                self.startup_error = Some(DesktopError::Window(error.to_string()));
                event_loop.exit();
                return;
            }
        };

        let size = window.inner_size();
        let mut renderer = RenderManager::new();
        if let Err(error) = renderer.init_surface(window.clone(), size.width, size.height) {
            eprintln!("surface initialisation failed: {error}");
            self.startup_error = Some(DesktopError::Startup(error.to_string()));
            event_loop.exit();
            return;
        }

        let app = GameApp::from_scene_with_external_storage(
            self.options.scene.clone(),
            self.options.seed,
            self.options.asset_source.clone(),
            self.options.scene_path.clone(),
            self.options.plugin.as_deref(),
            initial_storage,
        );
        let mut app = match app {
            Ok(app) => app,
            Err(error) => {
                self.startup_error = Some(DesktopError::Scene(error.to_string()));
                event_loop.exit();
                return;
            }
        };
        app.set_utc_date_override(self.options.date);
        if let Some(bank) = self.options.audio_bank.clone() {
            match AudioHandle::new(bank) {
                Ok(audio) => app.set_audio(audio),
                Err(error) => eprintln!("audio disabled: {error}"),
            }
        }

        let (canvas_w, canvas_h) = app.canvas_size();
        let graphics = match PreviewGraphics::new(
            &app,
            &renderer,
            self.initial_shader.take().as_deref(),
            None,
            self.options.plugin.as_deref(),
        ) {
            Ok(graphics) => graphics,
            Err(error) => {
                eprintln!("preview rendering setup failed: {error}");
                self.startup_error = Some(DesktopError::Startup(error.to_string()));
                event_loop.exit();
                return;
            }
        };

        let camera = app.camera_view();
        let clear = app.clear_color();
        let viewport = Some(viewport_for(
            self.options.phone_frame,
            size.width,
            size.height,
            (canvas_w, canvas_h),
        ));

        let proxy = self.proxy.clone();
        let hot_reload = match HotReload::new(
            &self.options.scene_path,
            self.options.shader_path.as_deref(),
            &self.options.asset_dirs,
            &self.options.shader_dirs,
            &self.options.script_dirs,
            move || {
                let _ = proxy.send_event(UserEvent::Reload);
            },
        ) {
            Ok(hot_reload) => Some(hot_reload),
            Err(error) => {
                eprintln!("[hot-reload] disabled: {error}");
                None
            }
        };

        window.request_redraw();
        let now = Instant::now();
        self.state = Some(PreviewState {
            persistent_storage,
            closing_turns: None,
            close_storage_failure: None,
            window,
            renderer,
            graphics: Some(graphics),
            batch: QuadBatch::new(),
            debug_overlay_batch: QuadBatch::with_capacity(256),
            quads: Vec::with_capacity(4096),
            app,
            clock: FixedClock::new(),
            last_frame: now,
            cadence: PreviewCadence::new(now),
            pointer: PointerState::default(),
            pointer_lock: pointer_lock::DesktopPointerLock::new(),
            active_viewport_drag: false,
            phone_frame: self.options.phone_frame,
            canvas: (canvas_w, canvas_h),
            camera,
            viewport,
            clear,
            hot_reload,
            declarative_pointer: self.options.plugin.is_none(),
            overlays: self.options.overlays,
            screenshot_writer: self.options.screenshot_writer,
            on_script_reload: self.options.on_script_reload.clone(),
            paused: false,
            step_once: false,
            timeline: FrameTimeline::new(),
            collisions: Vec::new(),
            ui_preview: UiPreview::new(),
            record_pending: Vec::with_capacity(64),
            recorded_events: Vec::new(),
            plugin: self.options.plugin.clone(),
            recording_enabled: self.options.record_out.is_some(),
        });
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(state) = self.state.as_mut() {
            if let Some(audio) = state.app.audio_mut() {
                let _ = audio.pause();
            }
            state.renderer.terminate_surface();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: UserEvent) {
        // A save happened while the window was idle: redraw now so the reload
        // poll runs even if the continuous loop were ever throttled.
        if let Some(state) = self.state.as_ref() {
            state.window.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.request_close(event_loop);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                match event.state {
                    ElementState::Pressed => {
                        if event.physical_key == PhysicalKey::Code(KeyCode::Escape) {
                            // Escape releases pointer lock before dismissing modals or exiting.
                            let unlocked = match self.state.as_mut() {
                                Some(state)
                                    if state.app.is_pointer_locked()
                                        || state.app.pointer_lock_requested()
                                        || state.pointer_lock.is_locked() =>
                                {
                                    state.pointer_lock.on_escape();
                                    pointer_lock::apply_cursor_grab(&state.window, false);
                                    state.app.set_pointer_lock_requested(false);
                                    state.app.set_pointer_locked(false);
                                    true
                                }
                                _ => false,
                            };
                            if unlocked {
                                return;
                            }
                            if let Some(state) = self.state.as_mut()
                                && state.app.captures_escape()
                            {
                                if !event.repeat {
                                    state.app.on_key_down("Escape");
                                }
                                state.window.request_redraw();
                                return;
                            }
                            // Back semantics: dismiss the top modal first.
                            let dismissed = match self.state.as_mut() {
                                Some(state) => {
                                    let consumed = state.ui_preview.back(&mut state.app);
                                    if !consumed {
                                        state.app.push_back_press();
                                    }
                                    consumed
                                }
                                None => false,
                            };
                            if !dismissed {
                                self.request_close(event_loop);
                            }
                        } else if !event.repeat
                            && let Some(state) = self.state.as_mut()
                        {
                            match event.physical_key {
                                PhysicalKey::Code(KeyCode::F1) => {
                                    state.overlays.safe_area = !state.overlays.safe_area;
                                }
                                PhysicalKey::Code(KeyCode::F2) => {
                                    state.overlays.collisions = !state.overlays.collisions;
                                }
                                PhysicalKey::Code(KeyCode::F3) => {
                                    state.overlays.frame_time = !state.overlays.frame_time;
                                }
                                PhysicalKey::Code(KeyCode::F4) => {
                                    state.overlays.ui_rects = !state.overlays.ui_rects;
                                }
                                PhysicalKey::Code(KeyCode::F5 | KeyCode::Pause) => {
                                    state.paused = !state.paused;
                                    log::info!(
                                        "preview {}",
                                        if state.paused { "paused" } else { "running" }
                                    );
                                }
                                PhysicalKey::Code(KeyCode::Period) => {
                                    state.paused = true;
                                    state.step_once = true;
                                }
                                PhysicalKey::Code(KeyCode::F12) => {
                                    state.app.request_screenshot(
                                        mp_runtime::ScreenshotRequest::save("preview"),
                                    );
                                }
                                PhysicalKey::Code(code) => {
                                    if let Some(dom) = keyboard::key_code_to_dom(code) {
                                        state.app.on_key_down(dom);
                                    }
                                }
                                _ => {}
                            }
                            state.window.request_redraw();
                        }
                    }
                    ElementState::Released => {
                        if let Some(state) = self.state.as_mut()
                            && let PhysicalKey::Code(code) = event.physical_key
                        {
                            if code == KeyCode::Escape && state.app.captures_escape() {
                                state.app.on_key_up("Escape");
                                state.window.request_redraw();
                            } else if let Some(dom) = keyboard::key_code_to_dom(code) {
                                state.app.on_key_up(dom);
                                state.window.request_redraw();
                            }
                        }
                    }
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(state) = self.state.as_mut() {
                    state.renderer.resize(size.width, size.height);
                    state.window.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(state) = self.state.as_mut() {
                    let size = state.window.inner_size();
                    state.renderer.resize(size.width.max(1), size.height.max(1));
                    state.window.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(state) = self.state.as_mut() {
                    let (width, height) = state.renderer.size().unwrap_or((1, 1));
                    let canvas = state.app.canvas_size();
                    let (lx, ly) =
                        canvas_position(state.phone_frame, position, width, height, canvas);
                    state.app.on_cursor_move(lx, ly);
                    if let Some(event) = state.pointer.cursor_moved(position) {
                        apply_touch(state, event);
                    }
                    state.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(state) = self.state.as_mut() {
                    state.app.clear_cursor();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(state) = self.state.as_mut() {
                    let (dx, dy) = match delta {
                        winit::event::MouseScrollDelta::LineDelta(x, y) => (x * 16.0, y * 16.0),
                        winit::event::MouseScrollDelta::PixelDelta(pos) => {
                            (pos.x as f32, pos.y as f32)
                        }
                    };
                    state.app.on_wheel(dx, dy);
                }
            }
            WindowEvent::MouseInput {
                state: button_state,
                button,
                ..
            } => {
                if let Some(state) = self.state.as_mut() {
                    if button == winit::event::MouseButton::Right
                        && button_state == ElementState::Pressed
                    {
                        if let Some([down, up]) = state.pointer.secondary_tap()
                            && apply_touch(state, down)
                        {
                            let _ = apply_touch(state, up);
                        }
                    } else if let Some(event) = state.pointer.mouse_input(button_state, button) {
                        let _ = apply_touch(state, event);
                    }
                    state.window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                if let Some(state) = self.state.as_mut() {
                    if state.pointer_lock.on_focus(focused) || !focused {
                        pointer_lock::apply_cursor_grab(&state.window, false);
                        state.app.set_pointer_locked(false);
                    }
                    if !focused {
                        state.app.clear_keys();
                        state.app.clear_cursor();
                    }
                    if let Some(event) = state.pointer.focused(focused) {
                        apply_touch(state, event);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw(event_loop);
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        if let winit::event::DeviceEvent::MouseMotion { delta: (dx, dy) } = event
            && let Some(state) = self.state.as_mut()
            && state.pointer_lock.should_forward_delta()
        {
            state.app.on_mouse_delta(dx as f32, dy as f32);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(state) = self.state.as_mut() {
            if let Some(turns) = state.closing_turns.as_mut() {
                // Two turns cover the entry provider backlog plus sixteen queued requests.
                match close_storage_turn(
                    &mut state.app,
                    &state.persistent_storage,
                    turns,
                    &mut state.close_storage_failure,
                ) {
                    Ok(false) => event_loop.set_control_flow(ControlFlow::Poll),
                    result => {
                        if let Err(error) = result {
                            self.startup_error = Some(DesktopError::Startup(format!("{error:?}")));
                        }
                        event_loop.exit();
                    }
                }
                return;
            }
            // Host replies must progress even when paused or no frame is drawn.
            pump_storage(&mut state.app, &state.persistent_storage);
            pump_ime(&mut state.app);
            if state.cadence.take_due(Instant::now()) {
                state.window.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(state.cadence.deadline()));
        }
    }
}

impl PreviewApp {
    fn request_close(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(state) = self.state.as_mut() {
            state.closing_turns.get_or_insert(2);
            if let Some(audio) = state.app.audio_mut() {
                let _ = audio.pause();
            }
        } else {
            event_loop.exit();
        }
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if state.closing_turns.is_some() {
            return;
        }
        if state.renderer.device_lost() {
            recover_preview_device(state, event_loop, &mut self.startup_error);
            return;
        }

        let now = Instant::now();
        let before_reload = revisions(&state.app);
        let reload_events = match state.hot_reload.as_mut() {
            Some(hot_reload) => hot_reload.poll(now),
            None => Vec::new(),
        };
        for event in reload_events {
            apply_reload(state, event);
        }

        let delta = now.duration_since(state.last_frame).as_secs_f64();
        state.last_frame = now;
        state.timeline.push((delta * 1000.0) as f32);
        let before_ticks = revisions(&state.app);
        if state.paused {
            if state.step_once {
                state.app.step();
                state.app.emit_runtime_hook_logs();
                pump_ime(&mut state.app);
                capture_recorded_input(state);
                state.ui_preview.step(mp_core::FIXED_TIMESTEP_SECS as f32);
                state.step_once = false;
            }
        } else {
            let steps = state.clock.advance(delta);
            for _ in 0..steps {
                state.app.step();
                state.app.emit_runtime_hook_logs();
                pump_ime(&mut state.app);
                capture_recorded_input(state);
            }
            state.ui_preview.step(delta as f32);
        }
        pointer_lock::sync(&state.window, &mut state.pointer_lock, &mut state.app);
        let current = revisions(&state.app);
        // Reset UiPreview only when the scene revision changes; preserve live
        // focus and scroll state across asset-only reloads.
        if before_reload.0 != current.0 {
            state.ui_preview = UiPreview::new();
        }
        // Attempt once per change, not on every frame of a failed revision.
        if before_ticks != current {
            let previous = state.graphics.as_ref();
            let shader = previous.map(|g| g.renderer2d.shader_source());
            match PreviewGraphics::new(
                &state.app,
                &state.renderer,
                shader,
                previous.map(|g| &g.textures),
                state.plugin.as_deref(),
            ) {
                Ok(graphics) => {
                    if let (Some(old), Some(mut backend)) =
                        (state.graphics.replace(graphics), state.renderer.backend())
                    {
                        old.destroy(&mut backend);
                    }
                }
                Err(error) => eprintln!("scene rendering setup failed: {error}"),
            }
        } else if before_reload != current
            && let Err(error) = state.refresh_textures()
        {
            eprintln!("[hot-reload] texture upload failed: {error}");
        }
        if let Some(error) = state.app.take_scene_error() {
            eprintln!("scene request failed: {error}");
        }
        if !state.textures_current() {
            return;
        }

        // Keep the swapchain in sync with the real window even if a resize event
        // was coalesced. Without this the aspect can squash on first paint.
        let window_size = state.window.inner_size();
        // A minimized window reports a zero-sized surface; skip the whole frame.
        if window_size.width == 0 || window_size.height == 0 {
            return;
        }
        state
            .renderer
            .resize(window_size.width.max(1), window_size.height.max(1));
        let (width, height) = state
            .renderer
            .size()
            .unwrap_or((window_size.width.max(1), window_size.height.max(1)));
        state.app.set_surface_size(Some([width, height]));
        let canvas = state.app.canvas_size();
        state.canvas = canvas;
        state.camera = state.app.camera_view();
        state.clear = state.app.clear_color();
        state.viewport = Some(viewport_for(state.phone_frame, width, height, canvas));
        // Simulate a notched phone when no host inset source exists.
        if state.phone_frame {
            let insets = phone_frame_insets(state.app.safe_area());
            state.app.set_safe_area(insets);
        }
        let insets = state.app.safe_area();
        let canvas_f = [canvas.0 as f32, canvas.1 as f32];
        state.app.quads_into(&mut state.quads);
        state.batch.clear();
        state.batch.extend(state.quads.iter().copied());
        // Lay the UI out first so overlays can reuse its rectangles.
        state.ui_preview.prepare(
            &mut state.app,
            canvas,
            (width, height),
            state.viewport,
            insets,
            &mut state.batch,
        );
        state.debug_overlay_batch.clear();
        if state.overlays.any() {
            if state.overlays.collisions {
                collect_collisions(&state.app, &mut state.collisions);
            }
            push_overlay_quads(
                state.overlays,
                insets,
                canvas_f,
                state.ui_preview.layout(),
                &state.collisions,
                &state.timeline,
                &mut state.debug_overlay_batch,
            );
        }
        state.renderer.set_clear_color(state.clear);

        let PreviewState {
            renderer,
            graphics,
            batch,
            debug_overlay_batch,
            canvas,
            camera,
            viewport,
            clear,
            app,
            ui_preview,
            ..
        } = state;
        let Some(graphics) = graphics.as_mut() else {
            return;
        };
        let (canvas, camera, viewport, clear_color) = (*canvas, *camera, *viewport, *clear);
        let Some(mut backend) = renderer.backend() else {
            return;
        };
        let format = renderer
            .surface_texture_format()
            .unwrap_or(mp_render::TextureFormat::Rgba8UnormSrgb);
        let mut cmd = mp_render::CommandList::new();
        graphics.renderer2d.begin_frame();
        graphics.materials.begin_frame();
        let stage_clears = if let Some(stage) = graphics.render_stage.as_mut() {
            stage.prepare(app, width, height);
            let clears = stage.clears_color();
            if !clears {
                cmd.clear_target(
                    "mp-desktop-clear",
                    mp_render::RenderTargetRef::Surface,
                    clear_color,
                );
            }
            stage.draw(&mut mp_runtime::render::FrameContext {
                backend: &mut backend,
                cmd: &mut cmd,
                target: mp_render::RenderTargetRef::Surface,
                format,
                width,
                height,
                clear_this_pass: clears,
                clear_color,
            });
            clears
        } else {
            cmd.clear_target(
                "mp-desktop-clear",
                mp_render::RenderTargetRef::Surface,
                clear_color,
            );
            false
        };
        let _ = stage_clears;
        let renderer2d = &mut graphics.renderer2d;
        renderer2d.record(
            &mut backend,
            &mut cmd,
            mp_render::RenderTargetRef::Surface,
            canvas,
            camera,
            viewport,
            batch,
        );
        material_draw::record_material_quads(
            app,
            &mut graphics.materials,
            &mut backend,
            &mut cmd,
            mp_render::RenderTargetRef::Surface,
            canvas,
            camera,
            viewport,
        );
        let mut first_instance = batch.len() as u32;
        renderer2d.record_scissored_at(
            &mut backend,
            &mut cmd,
            mp_render::RenderTargetRef::Surface,
            canvas,
            camera,
            viewport,
            ui_preview.base_batch_mut(),
            None,
            first_instance,
        );
        first_instance += ui_preview.base_batch_mut().len() as u32;
        for i in 0..ui_preview.scroll_count() {
            let (id, scissor) = ui_preview.scroll_pass(i);
            ui_preview.emit_scroll(app, id, canvas_f, insets);
            renderer2d.record_scissored_at(
                &mut backend,
                &mut cmd,
                mp_render::RenderTargetRef::Surface,
                canvas,
                camera,
                viewport,
                ui_preview.scroll_batch_mut(),
                scissor,
                first_instance,
            );
            first_instance += ui_preview.scroll_batch_mut().len() as u32;
        }
        renderer2d.record_scissored_at(
            &mut backend,
            &mut cmd,
            mp_render::RenderTargetRef::Surface,
            canvas,
            camera,
            viewport,
            ui_preview.overlay_batch_mut(),
            None,
            first_instance,
        );
        first_instance += ui_preview.overlay_batch_mut().len() as u32;
        renderer2d.record_scissored_at(
            &mut backend,
            &mut cmd,
            mp_render::RenderTargetRef::Surface,
            canvas,
            camera,
            viewport,
            debug_overlay_batch,
            None,
            first_instance,
        );
        match renderer.render_command_list(&cmd) {
            FrameStatus::Presented
            | FrameStatus::Skipped
            | FrameStatus::Reconfigured
            | FrameStatus::NoSurface => {}
            FrameStatus::FormatChanged(_) => {
                if let Err(error) = reconcile_format(state) {
                    self.startup_error = Some(DesktopError::Startup(error));
                    event_loop.exit();
                }
            }
            FrameStatus::DeviceLost => {
                recover_preview_device(state, event_loop, &mut self.startup_error);
            }
            FrameStatus::Lost => {
                let size = state.window.inner_size();
                if let Err(error) =
                    state
                        .renderer
                        .init_surface(state.window.clone(), size.width, size.height)
                {
                    self.startup_error = Some(DesktopError::Startup(error.to_string()));
                    event_loop.exit();
                } else if let Err(error) = reconcile_format(state) {
                    self.startup_error = Some(DesktopError::Startup(error));
                    event_loop.exit();
                }
            }
            FrameStatus::NoDevice => {
                self.startup_error = Some(DesktopError::Startup("no GPU device".into()));
                event_loop.exit();
            }
        }
        while state.app.take_clipboard_request() {
            state
                .app
                .apply_clipboard_reply(mp_runtime::host_requests::ClipboardReply {
                    ok: false,
                    text: None,
                    error: Some("clipboard_unavailable".into()),
                });
        }
        if let Some(req) = state.app.take_screenshot_request() {
            let PreviewState {
                renderer,
                graphics,
                batch,
                canvas,
                camera,
                viewport,
                app,
                ui_preview,
                screenshot_writer,
                clear,
                ..
            } = state;
            if let (Some(mut backend), Some(graphics)) = (renderer.backend(), graphics.as_mut()) {
                graphics.materials.begin_frame();
                let renderer2d = &mut graphics.renderer2d;
                let live_format = renderer.surface_texture_format();
                let (canvas, camera, viewport, clear_color) = (*canvas, *camera, *viewport, *clear);
                let result =
                    backend.capture_offscreen_rgba(width, height, |b, cmd, target_ref, fmt| {
                        let _ = renderer2d.rebuild_for_format(b, fmt);
                        let _ = graphics.materials.rebuild_for_format(b, fmt);
                        renderer2d.begin_frame();
                        if let Some(stage) = graphics.render_stage.as_mut() {
                            stage.prepare(app, width, height);
                            let clears = stage.clears_color();
                            if !clears {
                                cmd.clear_target("mp-desktop-shot-clear", target_ref, clear_color);
                            }
                            stage.draw(&mut mp_runtime::render::FrameContext {
                                backend: b,
                                cmd,
                                target: target_ref,
                                format: fmt,
                                width,
                                height,
                                clear_this_pass: clears,
                                clear_color,
                            });
                        } else {
                            cmd.clear_target("mp-desktop-shot-clear", target_ref, clear_color);
                        }
                        renderer2d.record_scissored_at(
                            b, cmd, target_ref, canvas, camera, viewport, batch, None, 0,
                        );
                        material_draw::record_material_quads(
                            app,
                            &mut graphics.materials,
                            b,
                            cmd,
                            target_ref,
                            canvas,
                            camera,
                            viewport,
                        );
                        if !req.hide_ui {
                            let mut first_instance = batch.len() as u32;
                            renderer2d.record_scissored_at(
                                b,
                                cmd,
                                target_ref,
                                canvas,
                                camera,
                                viewport,
                                ui_preview.base_batch_mut(),
                                None,
                                first_instance,
                            );
                            first_instance += ui_preview.base_batch_mut().len() as u32;
                            for i in 0..ui_preview.scroll_count() {
                                let (id, scissor) = ui_preview.scroll_pass(i);
                                ui_preview.emit_scroll(app, id, canvas_f, insets);
                                renderer2d.record_scissored_at(
                                    b,
                                    cmd,
                                    target_ref,
                                    canvas,
                                    camera,
                                    viewport,
                                    ui_preview.scroll_batch_mut(),
                                    scissor,
                                    first_instance,
                                );
                                first_instance += ui_preview.scroll_batch_mut().len() as u32;
                            }
                            renderer2d.record_scissored_at(
                                b,
                                cmd,
                                target_ref,
                                canvas,
                                camera,
                                viewport,
                                ui_preview.overlay_batch_mut(),
                                None,
                                first_instance,
                            );
                        }
                    });
                if let Some(format) = live_format {
                    let _ = renderer2d.rebuild_for_format(&mut backend, format);
                    let _ = graphics.materials.rebuild_for_format(&mut backend, format);
                }
                match result {
                    Ok(rgba) => {
                        let saved = if req.action.wants_save() || req.action.wants_share() {
                            let path = screenshot::output_path(&req.label, app.tick());
                            match screenshot::save_png(
                                &path,
                                width,
                                height,
                                &rgba,
                                *screenshot_writer,
                            ) {
                                Ok(()) => {
                                    log::info!("saved screenshot {}", path.display());
                                    Ok(Some(path.display().to_string()))
                                }
                                Err(e) => Err(e),
                            }
                        } else {
                            Ok(None)
                        };
                        app.push_screenshot_capture(mp_runtime::ScreenshotCapture {
                            width,
                            height,
                            rgba,
                            label: req.label.clone(),
                        });
                        match saved {
                            Ok(path) => app.apply_screenshot_reply(mp_runtime::ScreenshotReply {
                                ok: true,
                                label: req.label,
                                path,
                                error: None,
                            }),
                            Err(err) => {
                                log::error!("screenshot save failed: {err}");
                                app.apply_screenshot_reply(mp_runtime::ScreenshotReply {
                                    ok: false,
                                    label: req.label,
                                    path: None,
                                    error: Some(err),
                                });
                            }
                        }
                    }
                    Err(err) => {
                        log::error!("screenshot capture failed: {err}");
                        app.apply_screenshot_reply(mp_runtime::ScreenshotReply {
                            ok: false,
                            label: req.label,
                            path: None,
                            error: Some(err.to_string()),
                        });
                    }
                }
            }
        }
    }
}

fn rebuild_graphics_state(
    backend: &mut mp_render::WgpuBackend,
    format: mp_render::TextureFormat,
    renderer2d: &mut Renderer2D,
    materials: &mut mp_render_2d::Material2dCache,
) -> Result<(), String> {
    let old = renderer2d.format();
    materials.rebuild_for_format(backend, format)?;
    if let Err(error) = renderer2d.rebuild_for_format(backend, format) {
        let _ = materials.rebuild_for_format(backend, old);
        return Err(error);
    }
    Ok(())
}

fn reconcile_format(state: &mut PreviewState) -> Result<(), String> {
    let format = state
        .renderer
        .surface_texture_format()
        .ok_or("surface format unavailable")?;
    let mut backend = state.renderer.backend().ok_or("no GPU backend")?;
    let graphics = state
        .graphics
        .as_mut()
        .ok_or("preview graphics unavailable")?;
    rebuild_graphics_state(
        &mut backend,
        format,
        &mut graphics.renderer2d,
        &mut graphics.materials,
    )?;
    if let Some(plugin) = state.plugin.as_deref() {
        graphics.render_stage = None;
        graphics.render_stage = plugin.render_stage(&mut backend, format);
    }
    Ok(())
}

fn recover_preview_device(
    state: &mut PreviewState,
    event_loop: &ActiveEventLoop,
    failure: &mut Option<DesktopError>,
) -> bool {
    // Keep the last successfully loaded shader while dropping all GPU handles.
    let shader = state
        .graphics
        .take()
        .map(|graphics| graphics.renderer2d.shader_source().to_owned());
    state.renderer.reset_device();
    let size = state.window.inner_size();
    let rebuilt = state
        .renderer
        .init_surface(state.window.clone(), size.width, size.height)
        .map_err(|error| error.to_string())
        .and_then(|()| {
            PreviewGraphics::new(
                &state.app,
                &state.renderer,
                shader.as_deref(),
                None,
                state.plugin.as_deref(),
            )
        });
    match rebuilt {
        Ok(graphics) => {
            state.graphics = Some(graphics);
            state.last_frame = Instant::now();
            state.window.request_redraw();
            true
        }
        Err(error) => {
            *failure = Some(DesktopError::Startup(format!(
                "GPU device recreation failed: {error}"
            )));
            event_loop.exit();
            false
        }
    }
}

fn restore_preview_on_resume(state: &mut PreviewState) -> Result<(), String> {
    let plan = preview_resume_plan(state.renderer.has_surface(), state.graphics.is_some());
    if plan == PreviewResumePlan::Ready {
        return Ok(());
    }

    // Keep the last good shader when rebuilding a pipeline after suspend.
    let shader = state
        .graphics
        .as_ref()
        .map(|graphics| graphics.renderer2d.shader_source().to_owned());
    if plan == PreviewResumePlan::RecreateSurfaceAndGraphics {
        let size = state.window.inner_size();
        state
            .renderer
            .init_surface(state.window.clone(), size.width, size.height)
            .map_err(|error| format!("surface recreation failed: {error}"))?;
    }
    // Surface suspension retains the device, unlike recover_preview_device.
    let previous = state.graphics.as_ref().map(|graphics| &graphics.textures);
    let graphics = PreviewGraphics::new(
        &state.app,
        &state.renderer,
        shader.as_deref(),
        previous,
        state.plugin.as_deref(),
    )?;
    if let (Some(old), Some(mut backend)) =
        (state.graphics.replace(graphics), state.renderer.backend())
    {
        old.destroy(&mut backend);
    }
    Ok(())
}

/// Debug collision boxes: shape size scaled by the entity transform.
fn collect_collisions(app: &GameApp, out: &mut Vec<Aabb2d>) {
    out.clear();
    for id in app.world().ids() {
        let (Some(transform), Ok(shape)) = (
            app.world_transform(id),
            app.world().get::<&mp_schema::ShapeSdf>(id),
        ) else {
            continue;
        };
        let half = [
            shape.size[0] * 0.5 * transform.scale_x.abs(),
            shape.size[1] * 0.5 * transform.scale_y.abs(),
        ];
        if half[0] <= 0.0 || half[1] <= 0.0 {
            continue;
        }
        out.push(Aabb2d::from_center_half([transform.x, transform.y], half));
    }
}

/// Microseconds since the first pointer sample of this process.
///
/// Desktop input has no boot-relative clock, so a process-local origin is the
/// closest equivalent to Android's `MotionEvent.getEventTime()`. Only
/// differences within one run are meaningful.
fn input_timestamp_us() -> u64 {
    static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    ORIGIN
        .get_or_init(Instant::now)
        .elapsed()
        .as_micros()
        .try_into()
        .unwrap_or(u64::MAX)
}

fn accept_viewport_touch(
    active_drag: &mut bool,
    canvas: (u32, u32),
    x: f32,
    y: f32,
    phase: TouchPhase,
    pointer_id: u32,
) -> Option<(f32, f32)> {
    let Some((x, y)) = resolve_canvas_point(canvas, x, y, phase) else {
        if pointer_id == 0 && matches!(phase, TouchPhase::Down) {
            *active_drag = false;
        }
        return None;
    };
    if pointer_id == 0 {
        match phase {
            TouchPhase::Down => *active_drag = true,
            TouchPhase::Move if !*active_drag => return None,
            TouchPhase::Up | TouchPhase::Cancel => {
                if !*active_drag {
                    return None;
                }
                *active_drag = false;
            }
            _ => {}
        }
    }
    Some((x, y))
}

fn apply_touch(state: &mut PreviewState, event: TouchEvent) -> bool {
    let (width, height) = state.renderer.size().unwrap_or((1, 1));
    let canvas = state.app.canvas_size();
    let (x, y) = canvas_position(
        state.phone_frame,
        PhysicalPosition::new(event.x, event.y),
        width,
        height,
        canvas,
    );
    let Some((x, y)) = accept_viewport_touch(
        &mut state.active_viewport_drag,
        canvas,
        x,
        y,
        event.phase,
        event.pointer_id,
    ) else {
        return false;
    };
    let phase = match event.phase {
        TouchPhase::Down => mp_runtime::TouchPhase::Down,
        TouchPhase::Move => mp_runtime::TouchPhase::Move,
        TouchPhase::Up => mp_runtime::TouchPhase::Up,
        TouchPhase::Cancel => mp_runtime::TouchPhase::Cancel,
    };
    let touch = mp_runtime::TouchEvent {
        pointer_id: event.pointer_id,
        x,
        y,
        phase,
        timestamp_us: input_timestamp_us(),
    };
    if state.recording_enabled {
        state.record_pending.push(touch);
    }
    if state.ui_preview.touch(&mut state.app, touch) {
        return true;
    }
    state.app.push_touch_event(touch);
    if state.declarative_pointer && matches!(event.phase, TouchPhase::Down | TouchPhase::Move) {
        // Preserve M1 declarative preview dragging. Compiled games own steering
        // through the typed event above instead of a `player` name teleport.
        state.app.apply_pointer(x, y);
    }
    true
}

fn capture_recorded_input(state: &mut PreviewState) {
    if state.record_pending.is_empty() {
        return;
    }
    let tick = state.app.tick();
    state.recorded_events.extend(
        state
            .record_pending
            .drain(..)
            .map(|touch| recorded_input(tick, touch)),
    );
}

fn recorded_input(tick: u64, touch: mp_runtime::TouchEvent) -> InputEvent {
    InputEvent {
        hover: false,
        tick,
        target: None,
        target_name: None,
        x: touch.x,
        y: touch.y,
        phase: touch.phase,
        pointer_id: touch.pointer_id,
        timestamp_us: Some(touch.timestamp_us),
        key: None,
        pad: None,
        button: None,
        pressed: None,
        axis: None,
        value: None,
    }
}

fn apply_reload(state: &mut PreviewState, event: ReloadEvent) {
    match event {
        ReloadEvent::Scene { path, scene } => match state.app.reload_scene(*scene) {
            Ok(()) => {
                state.canvas = state.app.canvas_size();
                state.clear = state.app.clear_color();
                state.camera = state.app.camera_view();
                state.renderer.set_clear_color(state.clear);
                println!("[hot-reload] reloaded scene metadata {}", path.display());
            }
            Err(error) => eprintln!("[hot-reload] {}: {error}", path.display()),
        },
        ReloadEvent::Shader { path, source } => {
            let is_material = source.contains("fn fs_material");
            let accepted = match (state.renderer.backend(), state.graphics.as_mut()) {
                (Some(mut backend), Some(graphics)) if is_material => {
                    let refs = state.app.material_shader_refs();
                    let matched_key = material_draw::resolve_material_key(&refs, &path);
                    graphics
                        .materials
                        .load_or_reload(&mut backend, &matched_key, &source)
                        .is_ok()
                }
                (Some(mut backend), Some(graphics)) => {
                    graphics.renderer2d.set_shader(&mut backend, &source)
                }
                _ => false,
            };
            if accepted {
                state.window.request_redraw();
                println!("[hot-reload] reloaded {}", path.display());
            } else {
                eprintln!(
                    "[hot-reload] {}: WGSL rejected; keeping previous pipeline",
                    path.display()
                );
            }
        }
        ReloadEvent::Asset { path } => {
            if let Err(error) = state.app.reload_assets() {
                eprintln!("[hot-reload] {}: {error}", path.display());
            }
        }
        ReloadEvent::Script { path, source } => {
            let label = path.to_string_lossy();
            let result = match state.on_script_reload.as_ref() {
                Some(cb) => cb(&mut state.app, &path, &source),
                None => state.app.reload_script(&label, &source),
            };
            match result {
                Ok(()) => {
                    state.window.request_redraw();
                    println!("[hot-reload] reloaded script {}", path.display());
                }
                Err(message) => {
                    eprintln!(
                        "[hot-reload] {}: script rejected; keeping previous callbacks ({message})",
                        path.display()
                    );
                }
            }
        }
        ReloadEvent::Error { path, message } => {
            eprintln!("[hot-reload] {}: {message}", path.display());
        }
    }
}

fn load_shader(path: &Path) -> Result<String, DesktopError> {
    std::fs::read_to_string(path).map_err(|source| DesktopError::Shader {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        PreviewResumePlan, Renderer2D, TouchPhase, phone_frame_insets, preview_resume_plan,
        rebuild_graphics_state, recorded_input, resolve_canvas_point,
    };
    use mp_platform::SafeAreaInsets;

    #[test]
    fn recording_preserves_sub_tick_touch_timing() {
        use mp_runtime::save::VersionedSave;
        use mp_runtime::{GameApp, InputScript, TouchEvent, TouchPhase, replay::Replay};

        let down = TouchEvent {
            pointer_id: 3,
            x: 40.0,
            y: 80.0,
            phase: TouchPhase::Down,
            timestamp_us: 0,
        };
        let moved = TouchEvent {
            y: 60.0,
            phase: TouchPhase::Move,
            timestamp_us: 8_125,
            ..down
        };
        let script = InputScript {
            events: vec![recorded_input(1, down), recorded_input(1, moved)],
            ..InputScript::default()
        };
        // Decode the recorder's JSON through the runtime's generic JSON reader.
        let json = script.to_json_pretty().unwrap();
        let envelope = format!(r#"{{"version":1,"data":{json}}}"#);
        let script = VersionedSave::<InputScript>::from_json_expecting(&envelope, 1).unwrap();
        let scene = mp_schema::validate_scene(
            "recording.json",
            r#"{"name":"recording","canvas":{"width":100,"height":100}}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        Replay::new(&mut app, Some(script)).step(&mut app);
        assert_eq!(app.touch_events(), &[down, moved]);
    }

    #[test]
    fn surface_loss_on_resume_recreates_surface_and_graphics() {
        assert_eq!(
            preview_resume_plan(false, true),
            PreviewResumePlan::RecreateSurfaceAndGraphics
        );
        assert_eq!(
            preview_resume_plan(true, false),
            PreviewResumePlan::RebuildGraphics
        );
        assert_eq!(preview_resume_plan(true, true), PreviewResumePlan::Ready);
    }

    #[test]
    fn down_outside_canvas_is_dropped_and_move_is_clamped() {
        assert_eq!(
            resolve_canvas_point((100, 100), -5.0, 50.0, TouchPhase::Down),
            None
        );
        assert_eq!(
            resolve_canvas_point((100, 100), 50.0, 500.0, TouchPhase::Down),
            None
        );
        assert_eq!(
            resolve_canvas_point((100, 100), -5.0, 500.0, TouchPhase::Move),
            Some((0.0, 100.0))
        );
        assert_eq!(
            resolve_canvas_point((100, 100), 40.0, 60.0, TouchPhase::Up),
            Some((40.0, 60.0))
        );
    }

    #[test]
    fn phone_frame_defaults_insets_only_when_zero() {
        assert_eq!(
            phone_frame_insets(SafeAreaInsets::ZERO),
            SafeAreaInsets::new(0, 48, 0, 34)
        );
        let real = SafeAreaInsets::new(3, 24, 5, 66);
        assert_eq!(phone_frame_insets(real), real);
    }

    #[test]
    fn format_reconcile_rebuilds_renderer_and_materials() {
        let mut h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let initial = h.renderer().format();
        let backend = h.backend_mut();
        let mut renderer2d = Renderer2D::new(backend, initial).unwrap();
        let mut materials = mp_render_2d::Material2dCache::new(initial);
        materials
            .load_or_reload(
                backend,
                "tint.wgsl",
                "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return in.color * u.p0; }",
            )
            .unwrap();

        assert!(
            rebuild_graphics_state(
                backend,
                mp_render::TextureFormat::Depth24Plus,
                &mut renderer2d,
                &mut materials,
            )
            .is_err()
        );
        assert_eq!(renderer2d.format(), initial);
        assert_eq!(materials.format(), initial);

        assert!(
            rebuild_graphics_state(
                backend,
                mp_render::TextureFormat::Rgba8Unorm,
                &mut renderer2d,
                &mut materials,
            )
            .is_ok()
        );
        assert_eq!(renderer2d.format(), mp_render::TextureFormat::Rgba8Unorm);
        assert_eq!(materials.format(), mp_render::TextureFormat::Rgba8Unorm);
    }

    #[test]
    fn letterbox_down_blocks_drag_into_canvas_until_accepted_down() {
        use super::accept_viewport_touch;
        let mut active = false;
        assert_eq!(
            accept_viewport_touch(&mut active, (100, 100), -10.0, 50.0, TouchPhase::Down, 0),
            None
        );
        assert!(!active);
        assert_eq!(
            accept_viewport_touch(&mut active, (100, 100), 50.0, 50.0, TouchPhase::Move, 0),
            None
        );
        assert_eq!(
            accept_viewport_touch(&mut active, (100, 100), 50.0, 50.0, TouchPhase::Up, 0),
            None
        );
        assert_eq!(
            accept_viewport_touch(&mut active, (100, 100), 25.0, 50.0, TouchPhase::Down, 0),
            Some((25.0, 50.0))
        );
        assert!(active);
        assert_eq!(
            accept_viewport_touch(&mut active, (100, 100), -5.0, 50.0, TouchPhase::Move, 0),
            Some((0.0, 50.0))
        );
        assert_eq!(
            accept_viewport_touch(&mut active, (100, 100), 120.0, 50.0, TouchPhase::Up, 0),
            Some((100.0, 50.0))
        );
        assert!(!active);
    }
}

#[test]
fn preview_rejected_initial_shader_keeps_last_good_source() {
    let mut h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
    let format = h.renderer().format();
    let backend = h.backend_mut();
    let mut r = Renderer2D::new(backend, format).unwrap();
    assert!(apply_initial_shader(&mut r, backend, Some("invalid wgsl")).is_err());
    assert_eq!(r.shader_source(), DEFAULT_QUAD_SHADER);
}
