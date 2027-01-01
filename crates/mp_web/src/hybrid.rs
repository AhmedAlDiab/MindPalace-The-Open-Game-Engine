//! Async browser host loop for hybrid 3D scenes with a 2D HUD overlay.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use mp_audio::{AudioHandle, ClipBank};
use mp_platform::AssetSource;
use mp_render::GpuBackend;
use mp_render_2d::{QuadInstance, fit_viewport};
use mp_render_3d::Renderer3D;
use mp_runtime::GameApp;
use web_sys::Window;

pub use crate::hybrid_types::{Hybrid3DFrame, Hybrid3DView};

use crate::audio;
use crate::backend::selected_backend;
use crate::bundle::{WebOptions, validate_bundle_path};
use crate::dom;
use crate::error::WebError;
use crate::fetch;
use crate::host;
use crate::hybrid_render::HybridRenderHost;
use crate::input::{CanvasMapping, InputBindings, InputState};
use crate::platform::{self, BrowserPlatform};
use crate::portal_bridge::{self, PortalLifecycleAction, PortalLifecycleState};

/// Start the hybrid 3D browser host with default options.
pub fn start_hybrid_3d<F>(font_path: &str, mut frame: F) -> Result<(), wasm_bindgen::JsValue>
where
    F: for<'a> FnMut(&Hybrid3DView<'a>, &mut Vec<QuadInstance>) -> Hybrid3DFrame + 'static,
{
    start_hybrid_3d_with_setup(
        font_path,
        WebOptions::default(),
        |_, _, _| Ok(()),
        move |view, (), hud| frame(view, hud),
    )
}

/// Start the hybrid 3D browser host with explicit host options.
pub fn start_hybrid_3d_with_options<F>(
    font_path: &str,
    options: WebOptions,
    mut frame: F,
) -> Result<(), wasm_bindgen::JsValue>
where
    F: for<'a> FnMut(&Hybrid3DView<'a>, &mut Vec<QuadInstance>) -> Hybrid3DFrame + 'static,
{
    start_hybrid_3d_with_setup(
        font_path,
        options,
        |_, _, _| Ok(()),
        move |view, (), hud| frame(view, hud),
    )
}

/// Start the hybrid 3D browser host with a resource setup callback invoked on
/// initial startup and re-invoked automatically after GPU/device recovery.
pub fn start_hybrid_3d_with_setup<S, Setup, F>(
    font_path: &str,
    options: WebOptions,
    setup: Setup,
    frame: F,
) -> Result<(), wasm_bindgen::JsValue>
where
    S: 'static,
    Setup: FnMut(&mut dyn GpuBackend, &mut Renderer3D, &dyn AssetSource) -> Result<S, String>
        + 'static,
    F: for<'a> FnMut(&Hybrid3DView<'a>, &mut S, &mut Vec<QuadInstance>) -> Hybrid3DFrame + 'static,
{
    dom::install_panic_hook(&options.canvas_id);
    let window = dom::window().map_err(|error| wasm_bindgen::JsValue::from_str(error.message()))?;
    let canvas_id = options.canvas_id.clone();
    let font_path = font_path.to_owned();
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = run(window, font_path, options, setup, frame).await {
            dom::show_error_for(&canvas_id, &error.to_string());
        }
    });
    Ok(())
}

async fn run<S, Setup, F>(
    window: Window,
    font_path: String,
    options: WebOptions,
    mut setup: Setup,
    mut frame_cb: F,
) -> Result<(), WebError>
where
    Setup: FnMut(&mut dyn GpuBackend, &mut Renderer3D, &dyn AssetSource) -> Result<S, String>,
    F: for<'a> FnMut(&Hybrid3DView<'a>, &mut S, &mut Vec<QuadInstance>) -> Hybrid3DFrame,
{
    dom::mark_loading(&window, &options.canvas_id);
    validate_bundle_path(&font_path)
        .map_err(|error| WebError::new(format!("invalid font path {font_path:?}: {error}")))?;
    let loaded = fetch::load_bundle(&options).await?;
    let manifest = loaded.manifest;
    let source = loaded.source;
    if !manifest.assets.iter().any(|asset| asset == &font_path) {
        return Err(WebError::new(format!(
            "font path {font_path:?} is not listed in manifest assets"
        )));
    }
    let platform = BrowserPlatform::new(manifest.project_id.clone());
    let initial_storage = platform
        .hydrate_storage()
        .map_err(|error| WebError::new(format!("browser storage startup failed: {error}")))?;
    let mut app = if platform.storage_is_persistent() {
        GameApp::from_scene_with_external_storage(
            loaded.scene,
            manifest.seed,
            Some(Arc::clone(&source)),
            PathBuf::from(&manifest.scene),
            None,
            initial_storage,
        )
    } else {
        GameApp::from_scene_with_initial_storage(
            loaded.scene,
            manifest.seed,
            Some(Arc::clone(&source)),
            PathBuf::from(&manifest.scene),
            None,
            initial_storage,
        )
    }
    .map_err(|error| WebError::new(format!("game initialization failed: {error}")))?;
    app.set_audio(AudioHandle::null(ClipBank::new().into_shared()));
    app.prepare_initial_frame();
    app.emit_runtime_hook_logs();
    let backend = selected_backend(&options, &manifest);
    let canvas = dom::ensure_canvas(&window, &options.canvas_id)?;
    dom::mark_loading(&window, &options.canvas_id);
    let mut physical = host::physical_size(&window, &canvas)?;
    let mut render = HybridRenderHost::new(
        canvas.clone(),
        physical[0],
        physical[1],
        backend,
        &*source,
        &font_path,
        &mut setup,
    )
    .await?;
    let canvas = render.canvas().clone();
    let clamped = host::physical_size_clamped(&window, &canvas, render.max_texture_dimension_2d())?;
    if clamped != physical {
        physical = clamped;
        render.resize(physical[0], physical[1]);
    }
    let bridge = audio::create_bridge()?;
    let unlock_bridge = Rc::clone(&bridge);
    let input_state = Rc::new(RefCell::new(InputState::new()));
    let gesture_state = Rc::clone(&input_state);
    let gesture_canvas = canvas.clone();
    let unlock_audio: Rc<dyn Fn()> = Rc::new(move || {
        let _ = unlock_bridge.unlock();
        if gesture_state.borrow().look.should_request_on_gesture() {
            crate::pointer_lock::request_pointer_lock(&gesture_canvas);
        }
    });
    let _bindings = InputBindings::new(&window, &canvas, Rc::clone(&input_state), unlock_audio)?;
    let _look = crate::pointer_lock::LookListeners::new(&window, &canvas, Rc::clone(&input_state))?;
    let mut portal_lifecycle = PortalLifecycleState::new();
    if matches!(
        portal_lifecycle.on_resume(),
        Some(PortalLifecycleAction::GameplayStart)
    ) {
        portal_bridge::call_gameplay_start(&window);
    }
    let mut scratch = Vec::new();
    let mut frame = host::FrameState::new();
    let mut presented_frames: u64 = 0;
    loop {
        let timestamp = host::next_frame(&window).await?;
        let delta = frame.begin_frame(timestamp);
        portal_bridge::sync_portal_visibility(&window, &mut app, &mut portal_lifecycle);
        if window.document().is_some_and(|doc| doc.hidden()) {
            input_state.borrow_mut().look.on_blur_or_hidden();
        }
        let next_physical =
            host::physical_size_clamped(&window, &canvas, render.max_texture_dimension_2d())?;
        if next_physical != physical {
            physical = next_physical;
            render.resize(physical[0], physical[1]);
        }
        let (canvas_w, canvas_h) = app.canvas_size();
        let viewport = fit_viewport(
            physical[0],
            physical[1],
            canvas_w as f32 / canvas_h.max(1) as f32,
        );
        let mapping = CanvasMapping::new(physical, viewport, [canvas_w as f32, canvas_h as f32]);
        let (touches, key_actions, cursor, wheel) = {
            let mut input = input_state.borrow_mut();
            (
                input.take_touches(&mapping),
                input.take_key_actions(),
                input.take_cursor(&mapping),
                input.take_wheel(),
            )
        };
        if wheel != [0.0, 0.0] {
            app.on_wheel(wheel[0], wheel[1]);
        }
        if let Some(update) = cursor {
            match update {
                Some([x, y]) => app.on_cursor_move(x, y),
                None => app.clear_cursor(),
            }
        }
        for action in key_actions {
            match action {
                crate::keyboard_core::KeyAction::Down(code) => app.on_key_down(&code),
                crate::keyboard_core::KeyAction::Up(code) => app.on_key_up(&code),
                crate::keyboard_core::KeyAction::Blur => app.clear_keys(),
            }
        }
        crate::pointer_lock::sync_frame(&window, &canvas, &input_state, &mut app);
        crate::gamepad::poll_gamepads(&window, &mut app);
        for touch in touches {
            app.push_touch_event(touch);
        }
        platform::drain_platform(&mut app, &platform, &window)?;
        audio::pump_audio(&mut app, &bridge, delta, &mut scratch);
        if render
            .render_frame(
                &canvas,
                physical,
                &*source,
                &font_path,
                delta as f32,
                &app,
                &mut setup,
                &mut frame_cb,
            )
            .await?
        {
            presented_frames = presented_frames.saturating_add(1);
            dom::mark_ready(&canvas, render.active_backend(), presented_frames);
        }
    }
}
