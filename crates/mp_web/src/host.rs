//! Async browser host: bundle loading, app/platform setup, and the RAF loop.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use js_sys::{Function, Promise};
use mp_audio::{AudioHandle, ClipBank};
use mp_render_2d::fit_viewport;
use mp_runtime::{GameApp, GamePlugin};
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlCanvasElement, Window};

use crate::audio;
use crate::bundle::WebOptions;
use crate::dom;
use crate::error::WebError;
use crate::fetch::{self, LoadedBundle};
use crate::input::{CanvasMapping, InputBindings, InputState};
use crate::platform::{self, BrowserPlatform};
use crate::render::RenderHost;

pub(crate) const MAX_CANVAS_DIM: u32 = 8192;
const FIXED_DELTA: f64 = 1.0 / 60.0;
const MAX_FRAME_DELTA: f64 = 0.25;
const IDLE_GAP: f64 = 1.0;

pub(crate) struct FrameState {
    last_timestamp_ms: Option<f64>,
    accumulator: f64,
    warned_slow_sim: bool,
}

impl FrameState {
    pub(crate) fn new() -> Self {
        Self {
            last_timestamp_ms: None,
            accumulator: 0.0,
            warned_slow_sim: false,
        }
    }

    /// Return the clamped frame delta and clear the accumulator after idle gaps.
    pub(crate) fn begin_frame(&mut self, timestamp_ms: f64) -> f64 {
        let timestamp_ok = timestamp_ms.is_finite();
        let raw = match self.last_timestamp_ms {
            Some(previous) if timestamp_ok && timestamp_ms > previous => {
                (timestamp_ms - previous) / 1000.0
            }
            _ => 0.0,
        };
        if timestamp_ok {
            self.last_timestamp_ms = Some(timestamp_ms);
        }
        if !raw.is_finite() || raw <= 0.0 {
            return 0.0;
        }
        if raw > IDLE_GAP {
            self.accumulator = 0.0;
            return 0.0;
        }
        raw.min(MAX_FRAME_DELTA)
    }
}

/// Load the bundle, build the app and render host, then run until a fatal error.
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
    let scripted_plugin = build_script_plugin(&manifest, &source, plugin.is_some())?;
    let active_plugin: Option<Box<dyn GamePlugin>> = plugin.or(scripted_plugin);
    let bank = active_plugin
        .as_deref()
        .and_then(|plugin| plugin.audio_bank())
        .unwrap_or_else(|| ClipBank::new().into_shared());
    let scene_path = PathBuf::from(&manifest.scene);
    let mut app = if platform.storage_is_persistent() {
        GameApp::from_scene_with_external_storage(
            scene,
            manifest.seed,
            Some(source),
            scene_path,
            active_plugin.as_deref(),
            initial_storage,
        )
    } else {
        GameApp::from_scene_with_initial_storage(
            scene,
            manifest.seed,
            Some(source),
            scene_path,
            active_plugin.as_deref(),
            initial_storage,
        )
    }
    .map_err(|error| WebError::new(format!("game initialization failed: {error}")))?;
    app.set_audio(AudioHandle::null(bank));
    app.prepare_initial_frame();
    app.emit_runtime_hook_logs();
    if let Some(error) = app.script_error() {
        return Err(WebError::new(format!("script init failed: {error}")));
    }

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

    let mut frame = FrameState::new();
    let mut portal_lifecycle = crate::portal_bridge::PortalLifecycleState::new();
    if matches!(
        portal_lifecycle.on_resume(),
        Some(crate::portal_bridge::PortalLifecycleAction::GameplayStart)
    ) {
        crate::portal_bridge::call_gameplay_start(&window);
    }
    let mut scratch = Vec::new();
    let mut presented_frames: u64 = 0;
    loop {
        let timestamp = next_frame(&window).await?;
        let delta = frame.begin_frame(timestamp);
        crate::portal_bridge::sync_portal_visibility(&window, &mut app, &mut portal_lifecycle);
        if window.document().is_some_and(|doc| doc.hidden()) {
            input_state.borrow_mut().look.on_blur_or_hidden();
        }

        let next_physical =
            physical_size_clamped(&window, &canvas, render.max_texture_dimension_2d())?;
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
            if !render.route_touch(&mut app, touch) {
                app.push_touch_event(touch);
            }
        }

        frame.accumulator += delta;
        let max_ticks = manifest
            .max_ticks_per_frame
            .unwrap_or(options.max_ticks_per_frame)
            .max(1) as usize;
        let mut steps = 0usize;
        while frame.accumulator >= FIXED_DELTA && steps < max_ticks {
            app.step();
            render.step_ui(FIXED_DELTA as f32);
            if let Some(error) = app.script_error() {
                return Err(WebError::new(format!("script runtime error: {error}")));
            }
            frame.accumulator -= FIXED_DELTA;
            steps += 1;
        }
        if frame.accumulator >= FIXED_DELTA {
            if !frame.warned_slow_sim {
                frame.warned_slow_sim = true;
                let msg = format!(
                    "mindpalace: slow simulation frame clamped at max_ticks_per_frame={max_ticks}; dropping accumulated ticks"
                );
                #[cfg(target_arch = "wasm32")]
                web_sys::console::warn_1(&JsValue::from_str(&msg));
                #[cfg(not(target_arch = "wasm32"))]
                eprintln!("{msg}");
            }
            frame.accumulator = 0.0;
        }
        crate::pointer_lock::sync_request(
            &window,
            &canvas,
            &input_state,
            app.pointer_lock_requested(),
        );
        app.emit_runtime_hook_logs();
        platform::drain_platform(&mut app, &platform, &window)?;
        audio::pump_audio(&mut app, &bridge, delta, &mut scratch);
        if render
            .render_frame(&canvas, physical, &mut app, active_plugin.as_deref())
            .await?
        {
            presented_frames = presented_frames.saturating_add(1);
            dom::mark_ready(&canvas, render.active_backend(), presented_frames);
        }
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

#[cfg(feature = "scripting")]
fn build_script_plugin(
    manifest: &crate::bundle::BundleManifest,
    source: &std::sync::Arc<dyn mp_platform::AssetSource>,
    has_custom_plugin: bool,
) -> Result<Option<Box<dyn GamePlugin>>, WebError> {
    if !manifest.scripting || has_custom_plugin {
        return Ok(None);
    }
    let entry = manifest
        .script_entry
        .as_deref()
        .ok_or_else(|| WebError::new("manifest enables scripting without script_entry"))?;
    let script_src = source
        .read_string(std::path::Path::new(entry))
        .map_err(|error| WebError::new(format!("could not read script {entry}: {error}")))?;
    if let Some(diag) = mp_script::check_script_source(entry, &script_src)
        .into_iter()
        .next()
    {
        return Err(WebError::new(format!(
            "{}:{}: {}: {}",
            diag.file, diag.line, diag.code, diag.message
        )));
    }
    let config = mp_script::ScriptConfig {
        script_source: Some(std::sync::Arc::clone(source)),
        script_root_prefix: Some("scripts".to_owned()),
        seed: manifest.seed,
        ..mp_script::ScriptConfig::default()
    };
    Ok(Some(Box::new(mp_script::ScriptPlugin::from_source(
        entry, script_src, config,
    ))))
}

#[cfg(not(feature = "scripting"))]
fn build_script_plugin(
    manifest: &crate::bundle::BundleManifest,
    _source: &std::sync::Arc<dyn mp_platform::AssetSource>,
    has_custom_plugin: bool,
) -> Result<Option<Box<dyn GamePlugin>>, WebError> {
    if manifest.scripting && !has_custom_plugin {
        return Err(WebError::new(
            "manifest enables scripting, but this web binary was built without mp_web/scripting",
        ));
    }
    Ok(None)
}
