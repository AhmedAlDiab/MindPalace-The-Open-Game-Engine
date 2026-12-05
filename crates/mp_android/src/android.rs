//! The `GameActivity` event pump.

use std::time::{Duration, Instant};

use android_activity::{AndroidApp, MainEvent, PollEvent, WindowManagerFlags};
use mp_platform::lifecycle::ContentRect;
use mp_platform::{LifecycleEvent, PlatformServices, SafeAreaInsets, UiCommand, UiDispatcher};
use ndk::native_window::NativeWindow;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

use mp_render::{FrameStatus, RenderManager};

use crate::Game;

/// `ANativeWindow` + the zero-sized Android display handle.
///
/// `ndk::NativeWindow` implements `HasWindowHandle` but not
/// `HasDisplayHandle`, because Android has no display object to hand out. The
/// GLES and Vulkan Android backends only read the window handle, but `wgpu`'s
/// safe surface path insists on both and otherwise fails with
/// `MissingDisplayHandle`.
struct SurfaceWindow(NativeWindow);

impl SurfaceWindow {
    fn new(window: NativeWindow) -> Self {
        Self(window)
    }
}

impl HasWindowHandle for SurfaceWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for SurfaceWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}

/// Poll timeout: ~60 Hz. `poll_events` also returns early on a `Wake`.
const POLL_TIMEOUT: Duration = Duration::from_millis(16);

/// Maximum frame delta handed to `Game::update`, so a long pause or a slow
/// first frame cannot produce a giant simulation step.
const MAX_DELTA_SECONDS: f32 = 0.1;

/// Drive `game` until the activity is destroyed.
pub fn run<G>(app: AndroidApp, mut game: G)
where
    G: Game + 'static,
{
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("MindPalace")
            .with_max_level(log::LevelFilter::Info),
    );

    log::info!("android_main entered (GameActivity backend)");

    let mut renderer = RenderManager::new();
    let platform = AndroidPlatform::new(app.clone());
    let mut paused = true;
    let mut destroyed = false;
    let mut last_frame = Instant::now();

    loop {
        let mut init_window = false;
        let mut terminate_window = false;
        let mut resize_pending = false;
        let mut insets_pending = false;
        let mut events: Vec<LifecycleEvent> = Vec::new();

        app.poll_events(Some(POLL_TIMEOUT), |event| match event {
            PollEvent::Wake | PollEvent::Timeout => {}
            PollEvent::Main(main) => match main {
                MainEvent::InitWindow { .. } => init_window = true,
                MainEvent::TerminateWindow { .. } => terminate_window = true,
                MainEvent::WindowResized { .. } => resize_pending = true,
                MainEvent::RedrawNeeded { .. } => {}
                MainEvent::ContentRectChanged { .. } => insets_pending = true,
                MainEvent::GainedFocus => events.push(LifecycleEvent::FocusGained),
                MainEvent::LostFocus => events.push(LifecycleEvent::FocusLost),
                MainEvent::ConfigChanged { .. } => events.push(LifecycleEvent::ConfigChanged),
                MainEvent::LowMemory => events.push(LifecycleEvent::LowMemory),
                MainEvent::Start => events.push(LifecycleEvent::Start),
                MainEvent::Resume { .. } => {
                    paused = false;
                    last_frame = Instant::now();
                    events.push(LifecycleEvent::Resume);
                }
                MainEvent::Pause => {
                    paused = true;
                    events.push(LifecycleEvent::Pause);
                }
                MainEvent::Stop => events.push(LifecycleEvent::Stop),
                MainEvent::Destroy => {
                    destroyed = true;
                    events.push(LifecycleEvent::Destroy);
                }
                MainEvent::InsetsChanged { .. } => insets_pending = true,
                _ => {}
            },
            _ => {}
        });

        if destroyed {
            break;
        }

        // Order matters: a `TerminateWindow` must tear the surface down before
        // an `InitWindow` in the same batch configures a new one.
        if terminate_window {
            renderer.terminate_surface();
        }

        if init_window {
            if let Some(window) = app.native_window() {
                let width = window.width().max(1) as u32;
                let height = window.height().max(1) as u32;
                if let Err(error) = renderer.init_surface(SurfaceWindow::new(window), width, height)
                {
                    log::error!("failed to initialise surface: {error}");
                }
            } else {
                log::warn!("InitWindow delivered without a native window");
            }
        }

        if resize_pending {
            if let Some(window) = app.native_window() {
                let width = window.width().max(1) as u32;
                let height = window.height().max(1) as u32;
                renderer.resize(width, height);
            }
        }

        if insets_pending {
            let rect = app.content_rect();
            let content_rect = ContentRect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            };
            let (window_width, window_height) = app
                .native_window()
                .map(|window| (window.width().max(0) as u32, window.height().max(0) as u32))
                .filter(|(width, height)| *width > 0 && *height > 0)
                .unwrap_or((content_rect.width(), content_rect.height()));
            events.push(LifecycleEvent::InsetsChanged(
                SafeAreaInsets::from_content_rect(content_rect, window_width, window_height),
            ));
        }

        for event in events {
            if matches!(event, LifecycleEvent::Resume) {
                platform.set_keep_screen_on(true);
            }
            game.on_lifecycle(event);
        }

        if !paused && renderer.has_surface() {
            let now = Instant::now();
            let delta = now
                .duration_since(last_frame)
                .as_secs_f32()
                .min(MAX_DELTA_SECONDS);
            last_frame = now;

            game.update(delta);
            game.render(&mut renderer);

            match renderer.render_frame() {
                FrameStatus::Presented
                | FrameStatus::Skipped
                | FrameStatus::Reconfigured
                | FrameStatus::NoDevice => {}
                FrameStatus::Lost => {
                    log::warn!("surface lost; rebuilding from the current native window");
                    renderer.terminate_surface();
                    if let Some(window) = app.native_window() {
                        let width = window.width().max(1) as u32;
                        let height = window.height().max(1) as u32;
                        if let Err(error) =
                            renderer.init_surface(SurfaceWindow::new(window), width, height)
                        {
                            log::error!("surface recreation failed: {error}");
                        }
                    }
                }
                FrameStatus::NoSurface => {}
            }
        } else {
            // Do not let accumulated time become a huge delta on resume.
            last_frame = Instant::now();
        }
    }

    renderer.terminate_surface();
    log::info!("android_main exiting");
}

/// Android implementation of the platform seam.
///
/// Guard rail: `dispatch` never touches an Android SDK object on the game
/// thread. It posts the command with `run_on_java_main_thread`, which
/// `GameActivity` implements as `activity.runOnUiThread { ... }`.
#[derive(Clone)]
pub struct AndroidPlatform {
    app: AndroidApp,
}

impl AndroidPlatform {
    pub fn new(app: AndroidApp) -> Self {
        Self { app }
    }

    pub fn app(&self) -> &AndroidApp {
        &self.app
    }
}

impl UiDispatcher for AndroidPlatform {
    fn dispatch(&self, command: UiCommand) {
        let app = self.app.clone();
        self.app.run_on_java_main_thread(Box::new(move || {
            // M1 installs the JNI bridge here (Ads / Billing / GPGS). M0 only
            // proves the hop onto the Java main thread.
            log::info!("[ui-thread] {command}");
            let _ = &app;
        }));
    }
}

impl PlatformServices for AndroidPlatform {
    fn name(&self) -> &'static str {
        "android"
    }

    fn can_present(&self) -> bool {
        true
    }

    fn set_keep_screen_on(&self, keep_on: bool) {
        let flag = WindowManagerFlags::KEEP_SCREEN_ON;
        if keep_on {
            self.app.set_window_flags(flag, WindowManagerFlags::empty());
        } else {
            self.app.set_window_flags(WindowManagerFlags::empty(), flag);
        }
    }
}
