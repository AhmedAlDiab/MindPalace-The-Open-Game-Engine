//! Browser DOM helpers: window lookup, canvas setup, sizing, and error overlay.

use std::sync::{Mutex, Once};

use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Element, HtmlCanvasElement, Window};

use crate::error::WebError;

static PANIC_HOOK: Once = Once::new();
static PANIC_CANVAS_ID: Mutex<Option<String>> = Mutex::new(None);

/// Install a zero-dependency panic hook that logs payload + location and renders `#mp-web-error`.
pub(crate) fn install_panic_hook(canvas_id: &str) {
    if let Ok(mut guard) = PANIC_CANVAS_ID.lock() {
        *guard = Some(canvas_id.to_owned());
    }
    PANIC_HOOK.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let payload = info
                .payload()
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str));
            let location = info
                .location()
                .map(|loc| (loc.file(), loc.line(), loc.column()));
            let message = crate::error::format_panic_message(payload, location);
            let target = PANIC_CANVAS_ID
                .lock()
                .ok()
                .and_then(|guard| guard.clone())
                .unwrap_or_else(|| crate::DEFAULT_CANVAS_ID.to_owned());
            show_error_for(&target, &message);
        }));
    });
}

const CANVAS_STYLE: &str = "position:fixed;inset:0;width:100%;height:100%;background:#000;\
display:block;touch-action:none;";
const ERROR_STYLE: &str = "position:fixed;left:0;right:0;bottom:0;z-index:2147483647;margin:0;\
padding:12px 16px;max-height:50vh;overflow:auto;color:#ff5555;background:#000;font:13px/1.4 \
monospace;white-space:pre-wrap;word-break:break-word;";

/// Read the browser window or report a host error.
pub(crate) fn window() -> Result<Window, WebError> {
    web_sys::window().ok_or_else(|| WebError::new("browser window is unavailable"))
}

/// Find the requested canvas or create and style one on the document body.
pub(crate) fn ensure_canvas(window: &Window, id: &str) -> Result<HtmlCanvasElement, WebError> {
    let document = browser_document(window)?;
    let (canvas, created) = if let Some(element) = document.get_element_by_id(id) {
        (
            element
                .dyn_into::<HtmlCanvasElement>()
                .map_err(|_| WebError::new(format!("element #{id} is not a canvas")))?,
            false,
        )
    } else {
        let canvas = document
            .create_element("canvas")
            .map_err(|error| {
                WebError::new(format!("canvas creation failed: {}", js_error(&error)))
            })?
            .dyn_into::<HtmlCanvasElement>()
            .map_err(|_| WebError::new("created element is not a canvas"))?;
        canvas.set_id(id);
        document
            .body()
            .ok_or_else(|| WebError::new("browser document has no body"))?
            .append_child(&canvas)
            .map_err(|error| {
                WebError::new(format!("canvas insertion failed: {}", js_error(&error)))
            })?;
        (canvas, true)
    };
    if created || canvas.get_attribute("style").is_none() {
        canvas
            .set_attribute("style", CANVAS_STYLE)
            .map_err(|error| {
                WebError::new(format!("canvas styling failed: {}", js_error(&error)))
            })?;
    }
    Ok(canvas)
}

/// Resize the canvas backing store from its CSS box and DPR, clamped to `max_dim`.
///
/// A zero or invalid CSS box falls back to the canvas bounding rect and finally
/// to a single physical pixel so rendering never receives an empty target.
/// Dimensions are only assigned when they change, so per-frame checks do not
/// clear the canvas backing store.
pub(crate) fn sync_physical_size(
    window: &Window,
    canvas: &HtmlCanvasElement,
    max_dim: u32,
) -> Result<(u32, u32), WebError> {
    let (css_width, css_height) = css_size(window, canvas);
    let dpr = device_pixel_ratio(window);
    let max_dim = max_dim.max(1);
    let width = scale_dimension(css_width, dpr, max_dim);
    let height = scale_dimension(css_height, dpr, max_dim);
    if canvas.width() != width {
        canvas.set_width(width);
    }
    if canvas.height() != height {
        canvas.set_height(height);
    }
    Ok((width, height))
}

/// Record loading state before async bundle/GPU initialization completes.
pub(crate) fn mark_loading(window: &Window, canvas_id: &str) {
    if let Some(document) = window.document() {
        if let Some(root) = document.document_element() {
            let _ = root.set_attribute("data-mp-state", "loading");
            let _ = root.set_attribute("data-mp-frames", "0");
            let _ = root.remove_attribute("data-mp-backend");
        }
        if let Some(canvas) = document.get_element_by_id(canvas_id) {
            let _ = canvas.set_attribute("data-mp-state", "loading");
            let _ = canvas.set_attribute("data-mp-frames", "0");
            let _ = canvas.remove_attribute("data-mp-backend");
        }
    }
}

/// Record ready state only after a frame is submitted and presented.
pub(crate) fn mark_ready(canvas: &HtmlCanvasElement, backend: &str, frames: u64) {
    let frames_text = frames.to_string();
    let _ = canvas.set_attribute("data-mp-state", "ready");
    let _ = canvas.set_attribute("data-mp-backend", backend);
    let _ = canvas.set_attribute("data-mp-frames", &frames_text);
    if let Some(window) = web_sys::window()
        && let Some(document) = window.document()
        && let Some(root) = document.document_element()
    {
        let _ = root.set_attribute("data-mp-state", "ready");
        let _ = root.set_attribute("data-mp-backend", backend);
        let _ = root.set_attribute("data-mp-frames", &frames_text);
    }
}

/// Map the active `wgpu::Backend` to the public telemetry label.
pub(crate) fn backend_label(
    backend: mp_render::wgpu::Backend,
    fallback: crate::WebBackend,
) -> &'static str {
    match backend {
        mp_render::wgpu::Backend::BrowserWebGpu => "webgpu",
        mp_render::wgpu::Backend::Gl => "webgl",
        _ => fallback.as_str(),
    }
}

/// Show a readable error overlay and report the message to the console.
pub(crate) fn show_error(message: &str) {
    show_error_for(crate::DEFAULT_CANVAS_ID, message);
}

/// Show a readable error overlay for a specific canvas id and report to console.
pub(crate) fn show_error_for(canvas_id: &str, message: &str) {
    web_sys::console::error_1(&JsValue::from_str(message));
    log::error!("{message}");
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute("data-mp-state", "error");
    }
    if let Some(canvas) = document.get_element_by_id(canvas_id) {
        let _ = canvas.set_attribute("data-mp-state", "error");
    }
    if canvas_id != crate::DEFAULT_CANVAS_ID
        && let Some(canvas) = document.get_element_by_id(crate::DEFAULT_CANVAS_ID)
    {
        let _ = canvas.set_attribute("data-mp-state", "error");
    }
    if let Some(existing) = document.get_element_by_id("mp-web-error") {
        let _ = existing.set_attribute("style", ERROR_STYLE);
        existing.set_text_content(Some(message));
        return;
    }
    let Ok(element) = document.create_element("pre") else {
        return;
    };
    element.set_id("mp-web-error");
    let _ = element.set_attribute("style", ERROR_STYLE);
    element.set_text_content(Some(message));
    if let Some(body) = document.body() {
        let _ = body.append_child(&element);
    }
}

/// CSS-pixel bounding rect of an element as `[left, top, width, height]`.
pub(crate) fn element_rect(element: &Element) -> Option<[f64; 4]> {
    let rect = element.get_bounding_client_rect();
    let values = [rect.left(), rect.top(), rect.width(), rect.height()];
    values
        .iter()
        .all(|value| value.is_finite())
        .then_some(values)
}

pub(crate) fn js_error(error: &JsValue) -> String {
    error.as_string().unwrap_or_else(|| format!("{error:?}"))
}

fn browser_document(window: &Window) -> Result<Document, WebError> {
    window
        .document()
        .ok_or_else(|| WebError::new("browser document is unavailable"))
}

fn device_pixel_ratio(window: &Window) -> f64 {
    let ratio = window.device_pixel_ratio();
    if ratio.is_finite() && ratio > 0.0 {
        ratio.max(1.0)
    } else {
        1.0
    }
}

fn css_size(window: &Window, canvas: &HtmlCanvasElement) -> (f64, f64) {
    let rect = element_rect(canvas).unwrap_or([0.0; 4]);
    let rect_width = rect[2];
    let rect_height = rect[3];
    if usable(rect_width) && usable(rect_height) {
        return (rect_width, rect_height);
    }
    let inner_width = window
        .inner_width()
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0);
    let inner_height = window
        .inner_height()
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0);
    if usable(inner_width) && usable(inner_height) {
        return (inner_width, inner_height);
    }
    (rect_width.max(inner_width), rect_height.max(inner_height))
}

fn usable(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn scale_dimension(css: f64, dpr: f64, max_dim: u32) -> u32 {
    let scaled = (css * dpr).round();
    if !css.is_finite() || !scaled.is_finite() || scaled < 1.0 {
        return 1;
    }
    scaled.min(f64::from(max_dim)) as u32
}
