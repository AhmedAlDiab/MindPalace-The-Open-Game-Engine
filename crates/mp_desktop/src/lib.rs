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

mod hot_reload;
mod input;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use mp_core::{Color, FixedClock};
use mp_render::{
    DEFAULT_SDF_SHADER, FrameStatus, RenderManager, ViewportRect, fit_viewport, phone_viewport,
};
use mp_runtime::GameApp;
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
    Reload,
}

/// Why the preview could not run.
#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    #[error("event loop failed: {0}")]
    EventLoop(String),
    #[error("window creation failed: {0}")]
    Window(String),
    #[error("renderer failed: {0}")]
    Render(#[from] mp_render::RenderError),
}

/// Options for [`run`].
#[derive(Clone, Debug)]
pub struct PreviewOptions {
    pub title: String,
    pub scene: Scene,
    /// Scene file on disk. Its parent directory is watched for hot reload.
    pub scene_path: PathBuf,
    pub phone_frame: bool,
    /// Optional WGSL file that is loaded and watched for hot reload.
    pub shader_path: Option<PathBuf>,
}

/// Open the preview window and block until it is closed.
pub fn run(options: PreviewOptions) -> Result<(), DesktopError> {
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|error| DesktopError::EventLoop(error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = PreviewApp {
        options,
        state: None,
        proxy: event_loop.create_proxy(),
    };
    event_loop
        .run_app(&mut app)
        .map_err(|error| DesktopError::EventLoop(error.to_string()))
}

struct PreviewState {
    window: Arc<Window>,
    renderer: RenderManager,
    app: GameApp,
    clock: FixedClock,
    last_frame: Instant,
    pointer: PointerState,
    phone_frame: bool,
    hot_reload: Option<HotReload>,
}

struct PreviewApp {
    options: PreviewOptions,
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

impl ApplicationHandler<UserEvent> for PreviewApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }

        let attributes = Window::default_attributes()
            .with_title(self.options.title.clone())
            .with_inner_size(LogicalSize::new(405.0, 900.0))
            .with_min_inner_size(LogicalSize::new(180.0, 320.0));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                log::error!("window creation failed: {error}");
                event_loop.exit();
                return;
            }
        };

        let size = window.inner_size();
        let mut renderer = RenderManager::new();
        if let Err(error) = renderer.init_surface(window.clone(), size.width, size.height) {
            log::error!("surface initialisation failed: {error}");
            event_loop.exit();
            return;
        }

        let app = match GameApp::from_scene(self.options.scene.clone(), 1) {
            Ok(app) => app,
            Err(error) => {
                log::error!("scene build failed: {error}");
                event_loop.exit();
                return;
            }
        };

        let (canvas_w, canvas_h) = app.canvas_size();
        renderer.set_canvas_size(canvas_w, canvas_h);
        renderer.set_clear_color(color_from_linear(app.clear_color_linear()));
        renderer.set_camera(app.camera_view());

        if let Some(path) = self.options.shader_path.as_deref() {
            match load_shader(path) {
                Ok(source) => {
                    renderer.set_sdf_shader(Some(&source));
                }
                Err(error) => eprintln!("[hot-reload] shader load failed: {error}"),
            }
        }

        let proxy = self.proxy.clone();
        let hot_reload = match HotReload::new(
            &self.options.scene_path,
            self.options.shader_path.as_deref(),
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
        self.state = Some(PreviewState {
            window,
            renderer,
            app,
            clock: FixedClock::new(),
            last_frame: Instant::now(),
            pointer: PointerState::default(),
            phone_frame: self.options.phone_frame,
            hot_reload,
        });
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(state) = self.state.as_mut() {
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
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && event.physical_key == PhysicalKey::Code(KeyCode::Escape)
                {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(state) = self.state.as_mut() {
                    state.renderer.resize(size.width, size.height);
                    state.window.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(state) = self.state.as_mut() {
                    if let Some(event) = state.pointer.cursor_moved(position) {
                        apply_touch(state, event);
                    }
                    state.window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: button_state,
                button,
                ..
            } => {
                if let Some(state) = self.state.as_mut() {
                    if let Some(event) = state.pointer.mouse_input(button_state, button) {
                        apply_touch(state, event);
                    }
                    state.window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                if let Some(state) = self.state.as_mut() {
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

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(state) = self.state.as_ref() {
            // Keep the preview animated and polling hot reload even when the
            // pointer is still. `ControlFlow::Poll` keeps this loop running.
            state.window.request_redraw();
        }
    }
}

impl PreviewApp {
    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = self.state.as_mut() else {
            return;
        };

        let now = Instant::now();
        let reload_events = match state.hot_reload.as_mut() {
            Some(hot_reload) => hot_reload.poll(now),
            None => Vec::new(),
        };
        for event in reload_events {
            apply_reload(state, event);
        }

        let delta = now.duration_since(state.last_frame).as_secs_f64();
        state.last_frame = now;
        let steps = state.clock.advance(delta);
        for _ in 0..steps {
            state.app.step();
        }

        let (width, height) = state.renderer.size().unwrap_or((1, 1));
        let canvas = state.app.canvas_size();

        state.renderer.set_canvas_size(canvas.0, canvas.1);
        state.renderer.set_camera(state.app.camera_view());
        state
            .renderer
            .set_clear_color(color_from_linear(state.app.clear_color_linear()));
        state
            .renderer
            .set_viewport(Some(viewport_for(state.phone_frame, width, height, canvas)));

        let quads = state.app.quads();
        match state.renderer.render_frame_with(&quads) {
            FrameStatus::Presented
            | FrameStatus::Skipped
            | FrameStatus::Reconfigured
            | FrameStatus::NoSurface => {}
            FrameStatus::Lost => {
                let size = state.window.inner_size();
                if let Err(error) =
                    state
                        .renderer
                        .init_surface(state.window.clone(), size.width, size.height)
                {
                    log::error!("surface rebuild failed: {error}");
                    event_loop.exit();
                }
            }
            FrameStatus::NoDevice => {
                log::error!("no GPU device");
                event_loop.exit();
            }
        }
    }
}

fn apply_touch(state: &mut PreviewState, event: TouchEvent) {
    if !matches!(event.phase, TouchPhase::Down | TouchPhase::Move) {
        return;
    }
    let (width, height) = state.renderer.size().unwrap_or((1, 1));
    let canvas = state.app.canvas_size();
    let (x, y) = canvas_position(
        state.phone_frame,
        PhysicalPosition::new(event.x, event.y),
        width,
        height,
        canvas,
    );
    state.app.apply_pointer(x, y);
}

fn apply_reload(state: &mut PreviewState, event: ReloadEvent) {
    match event {
        ReloadEvent::Scene { path, scene } => match state.app.reload_scene(scene) {
            Ok(()) => {
                let (width, height) = state.app.canvas_size();
                state.renderer.set_canvas_size(width, height);
                state
                    .renderer
                    .set_clear_color(color_from_linear(state.app.clear_color_linear()));
                state.renderer.set_camera(state.app.camera_view());
                state.window.request_redraw();
                println!("[hot-reload] reloaded {}", path.display());
            }
            Err(error) => eprintln!("[hot-reload] {}: {error}", path.display()),
        },
        ReloadEvent::Shader { path, source } => {
            if state.renderer.set_sdf_shader(Some(&source)) {
                state.window.request_redraw();
                println!("[hot-reload] reloaded {}", path.display());
            } else {
                eprintln!(
                    "[hot-reload] {}: WGSL rejected; keeping previous pipeline",
                    path.display()
                );
            }
        }
        ReloadEvent::Error { path, message } => {
            eprintln!("[hot-reload] {}: {message}", path.display());
        }
    }
}

fn color_from_linear(linear: [f32; 4]) -> Color {
    Color::new(linear[0], linear[1], linear[2], linear[3])
}

fn load_shader(path: &Path) -> std::io::Result<String> {
    if path.exists() {
        std::fs::read_to_string(path)
    } else {
        std::fs::write(path, DEFAULT_SDF_SHADER)?;
        Ok(DEFAULT_SDF_SHADER.to_owned())
    }
}
