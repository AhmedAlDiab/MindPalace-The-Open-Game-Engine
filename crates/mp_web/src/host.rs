//! Async browser host: bundle loading, app/platform setup, and the RAF loop.

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Function, Promise};
use mp_audio::{AudioHandle, ClipBank};
use mp_render_2d::fit_viewport;
use mp_runtime::GamePlugin;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlCanvasElement, Window};

use crate::audio;
use crate::bundle::WebOptions;
use crate::dom;
use crate::error::WebError;
use crate::fetch::{self, LoadedBundle};
use crate::host_loop;
use crate::input::{CanvasMapping, InputBindings, InputState};
use crate::lifecycle_flush::LifecycleFlushListeners;
use crate::platform::{self, BrowserPlatform};
use crate::render::RenderHost;

pub(crate) const MAX_CANVAS_DIM: u32 = 8192;

/// Load the bundle, build the app and render host, then run until a fatal error.
// LifecycleFlushListeners uses try_borrow_mut and defers flushes while render_frame awaits.
#[allow(clippy::await_holding_refcell_ref)]
pub(crate) async fn run(
    window: Window,
    plugin: Option<Box<dyn GamePlugin>>,
    options: WebOptions,
    stage_factory: Option<crate::render_resources::AsyncStageFactory>,
) -> Result<(), WebError> {
    dom::mark_loading(&window, &options.canvas_id);
    let loaded = fetch::load_bundle(&options).await?;
    let LoadedBundle {
        manifest,
        source,
        scene,
    } = loaded;
    let platform = BrowserPlatform::new(manifest.project_id.clone());
    let initial_storage = platform
        .hydrate_storage()
        .map_err(|error| WebError::new(format!("browser storage startup failed: {error}")))?;
    let scripted_plugin = host_loop::build_script_plugin(&manifest, &source, plugin.is_some())?;
    let active_plugin: Option<Box<dyn GamePlugin>> = plugin.or(scripted_plugin);
    let bank = active_plugin
        .as_deref()
        .and_then(|plugin| plugin.audio_bank())
        .unwrap_or_else(|| ClipBank::new().into_shared());
    let mut app = host_loop::build_web_app(
        scene,
        &manifest,
        source,
        active_plugin.as_deref(),
        initial_storage,
        platform.storage_is_persistent(),
    )?;
    app.set_audio(AudioHandle::null(bank));
    host_loop::finish_web_app_init(&mut app)?;

    let backend = crate::backend::selected_backend(&options, &manifest);
    let canvas = dom::ensure_canvas(&window, &options.canvas_id)?;
    dom::mark_loading(&window, &options.canvas_id);
    let mut physical = physical_size(&window, &canvas)?;
    let mut render = RenderHost::new(
        canvas.clone(),
        physical[0],
        physical[1],
        &app,
        backend,
        active_plugin.as_deref(),
        stage_factory,
    )
    .await?;
    let canvas = render.canvas().clone();
    let max_dim = render.max_texture_dimension_2d();
    let clamped = physical_size_clamped(&window, &canvas, max_dim)?;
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
    let app = Rc::new(RefCell::new(app));
    let flush_listeners = LifecycleFlushListeners::new(&window, Rc::clone(&app), platform.clone())?;

    let mut frame = host_loop::FrameState::new();
    let mut portal_lifecycle = crate::portal_bridge::PortalLifecycleState::new();
    if matches!(
        portal_lifecycle.on_resume(),
        Some(crate::portal_bridge::PortalLifecycleAction::GameplayStart)
    ) {
        crate::portal_bridge::call_gameplay_start(&window);
    }
    let mut scratch = Vec::new();
    let mut presented_frames: u64 = 0;
    let max_ticks = host_loop::effective_max_ticks(&manifest, &options);
    loop {
        let timestamp = next_frame(&window).await?;
        let delta = frame.begin_frame(timestamp);
        let next_physical =
            physical_size_clamped(&window, &canvas, render.max_texture_dimension_2d())?;
        if next_physical != physical {
            physical = next_physical;
            render.resize(physical[0], physical[1]);
        }
        {
            let mut app_ref = app.borrow_mut();
            flush_listeners.drain_deferred(&mut app_ref, &platform)?;
            crate::portal_bridge::sync_portal_visibility(
                &window,
                &mut app_ref,
                &mut portal_lifecycle,
            );
            if window.document().is_some_and(|doc| doc.hidden()) {
                input_state.borrow_mut().look.on_blur_or_hidden();
            }

            let (canvas_w, canvas_h) = app_ref.canvas_size();
            let viewport = fit_viewport(
                physical[0],
                physical[1],
                canvas_w as f32 / canvas_h.max(1) as f32,
            );
            let mapping =
                CanvasMapping::new(physical, viewport, [canvas_w as f32, canvas_h as f32]);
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
                app_ref.on_wheel(wheel[0], wheel[1]);
            }
            if let Some(update) = cursor {
                match update {
                    Some([x, y]) => app_ref.on_cursor_move(x, y),
                    None => app_ref.clear_cursor(),
                }
            }
            for action in key_actions {
                match action {
                    crate::keyboard_core::KeyAction::Down(code) => app_ref.on_key_down(&code),
                    crate::keyboard_core::KeyAction::Up(code) => app_ref.on_key_up(&code),
                    crate::keyboard_core::KeyAction::Blur => app_ref.clear_keys(),
                }
            }
            crate::pointer_lock::sync_frame(&window, &canvas, &input_state, &mut app_ref);
            crate::gamepad::poll_gamepads(&window, &mut app_ref);
            for touch in touches {
                if !render.route_touch(&mut app_ref, touch) {
                    app_ref.push_touch_event(touch);
                }
            }

            frame.step_fixed(&mut app_ref, delta, max_ticks, || {
                render.step_ui(host_loop::FIXED_DELTA as f32);
            })?;
            crate::pointer_lock::sync_request(
                &window,
                &canvas,
                &input_state,
                app_ref.pointer_lock_requested(),
            );
            app_ref.emit_runtime_hook_logs();
            platform::drain_platform(&mut app_ref, &platform, &window)?;
            audio::pump_audio(&mut app_ref, &bridge, delta, &mut scratch);
        }
        let presented = {
            let mut app_ref = app.borrow_mut();
            render
                .render_frame(&canvas, physical, &mut app_ref, active_plugin.as_deref())
                .await?
        };
        if presented {
            presented_frames = presented_frames.saturating_add(1);
            dom::mark_ready(&canvas, render.active_backend(), presented_frames);
        }
        flush_listeners.drain_deferred(&mut app.borrow_mut(), &platform)?;
    }
}

pub(crate) fn physical_size(
    window: &Window,
    canvas: &HtmlCanvasElement,
) -> Result<[u32; 2], WebError> {
    physical_size_clamped(window, canvas, MAX_CANVAS_DIM)
}

pub(crate) fn physical_size_clamped(
    window: &Window,
    canvas: &HtmlCanvasElement,
    max_dim: u32,
) -> Result<[u32; 2], WebError> {
    let limit = max_dim.clamp(1, MAX_CANVAS_DIM);
    let (width, height) = dom::sync_physical_size(window, canvas, limit)?;
    Ok([width.max(1), height.max(1)])
}

pub(crate) async fn next_frame(window: &Window) -> Result<f64, WebError> {
    let target = window.clone();
    let promise = Promise::new(&mut move |resolve: Function, reject: Function| {
        if let Err(error) = target.request_animation_frame(&resolve) {
            let _ = reject.call1(&JsValue::UNDEFINED, &error);
        }
    });
    let value = JsFuture::from(promise).await.map_err(|error| {
        WebError::new(format!("animation frame failed: {}", dom::js_error(&error)))
    })?;
    Ok(value.as_f64().unwrap_or(0.0))
}
