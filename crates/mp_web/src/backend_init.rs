//! Bounded browser GPU backend initialization with WebGPU -> WebGL2 fallback.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use mp_render::RenderManager;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::HtmlCanvasElement;

use crate::WebBackend;
use crate::error::WebError;

/// Maximum time to wait for WebGPU adapter/device acquisition under `auto`
/// before falling back to WebGL2.
pub(crate) const WEBGPU_INIT_TIMEOUT_MS: i32 = 4_000;

/// Initialize a browser [`RenderManager`] for the requested backend.
///
/// When [`WebBackend::Auto`] is selected, probes `navigator.gpu.requestAdapter()`
/// with a bounded timeout before touching the canvas. If unavailable, null,
/// rejected, or timed out, initializes WebGL2 directly on the untouched canvas.
/// If WebGPU fails after touching the canvas, replaces the `<canvas>` node
/// before falling back to WebGL2 so browsers never hit a same-canvas context lock.
pub(crate) async fn init_browser_manager(
    canvas: HtmlCanvasElement,
    width: u32,
    height: u32,
    backend: WebBackend,
) -> Result<(RenderManager, HtmlCanvasElement), WebError> {
    if backend == WebBackend::Auto {
        if let Err(reason) = probe_webgpu_adapter(WEBGPU_INIT_TIMEOUT_MS).await {
            log::warn!(
                "WebGPU adapter probe failed under auto backend ({reason}); using WebGL2 on untouched canvas"
            );
            let manager = init_single(canvas.clone(), width, height, WebBackend::WebGl2).await?;
            log::info!("WebGL2 fallback initialized successfully on untouched canvas");
            return Ok((manager, canvas));
        }
        match race_timeout(
            init_single(canvas.clone(), width, height, WebBackend::WebGpu),
            WEBGPU_INIT_TIMEOUT_MS,
        )
        .await
        {
            Ok(manager) => return Ok((manager, canvas)),
            Err(reason) => {
                log::warn!(
                    "WebGPU initialization failed under auto backend ({reason}); falling back to WebGL2"
                );
                let fallback_canvas =
                    crate::dom::replace_canvas_node(&canvas).unwrap_or_else(|e| {
                        log::warn!(
                            "canvas replacement before WebGL2 fallback failed ({e}); reusing canvas"
                        );
                        canvas
                    });
                let manager =
                    init_single(fallback_canvas.clone(), width, height, WebBackend::WebGl2).await?;
                log::info!("WebGL2 fallback initialized successfully after replacing canvas");
                return Ok((manager, fallback_canvas));
            }
        }
    }
    let manager = init_single(canvas.clone(), width, height, backend).await?;
    Ok((manager, canvas))
}

async fn probe_webgpu_adapter(timeout_ms: i32) -> Result<(), String> {
    let window = web_sys::window().ok_or_else(|| "browser window is unavailable".to_owned())?;
    let navigator = js_sys::Reflect::get(&window, &JsValue::from_str("navigator"))
        .map_err(|e| crate::dom::js_error(&e))?;
    let gpu = js_sys::Reflect::get(&navigator, &JsValue::from_str("gpu"))
        .map_err(|e| crate::dom::js_error(&e))?;
    if gpu.is_null() || gpu.is_undefined() {
        return Err("navigator.gpu is unavailable".to_owned());
    }
    let request_adapter = js_sys::Reflect::get(&gpu, &JsValue::from_str("requestAdapter"))
        .map_err(|e| crate::dom::js_error(&e))?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "navigator.gpu.requestAdapter is not a function".to_owned())?;
    let promise = request_adapter
        .call0(&gpu)
        .map_err(|e| crate::dom::js_error(&e))?
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| "navigator.gpu.requestAdapter did not return a Promise".to_owned())?;
    let adapter = race_timeout(
        async move {
            JsFuture::from(promise)
                .await
                .map_err(|e| WebError::new(crate::dom::js_error(&e)))
        },
        timeout_ms,
    )
    .await?;
    if adapter.is_null() || adapter.is_undefined() {
        return Err("navigator.gpu.requestAdapter() returned null".to_owned());
    }
    Ok(())
}

async fn init_single(
    canvas: HtmlCanvasElement,
    width: u32,
    height: u32,
    backend: WebBackend,
) -> Result<RenderManager, WebError> {
    let mut manager = RenderManager::new_browser(backend.into()).await;
    manager
        .init_canvas(canvas, width, height)
        .await
        .map_err(|error| {
            WebError::new(format!(
                "browser canvas initialization failed for backend {}: {error}",
                backend.as_str()
            ))
        })?;
    Ok(manager)
}

async fn race_timeout<F, T>(future: F, timeout_ms: i32) -> Result<T, String>
where
    F: Future<Output = Result<T, WebError>>,
{
    let Some(timer) = TimeoutHandle::new(timeout_ms) else {
        return future.await.map_err(|e| e.to_string());
    };
    let raced = TimeoutRace {
        work: Box::pin(future),
        timer,
        timeout_ms,
    };
    raced.await
}

type TimeoutCallbackSlot = Rc<RefCell<Option<Closure<dyn FnMut()>>>>;

struct TimeoutHandle {
    future: JsFuture,
    timer_id: Option<i32>,
    _callback: TimeoutCallbackSlot,
}

impl TimeoutHandle {
    fn new(timeout_ms: i32) -> Option<Self> {
        let window = web_sys::window()?;
        let set_timeout = js_sys::Reflect::get(&window, &JsValue::from_str("setTimeout"))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        let callback_slot: TimeoutCallbackSlot = Rc::new(RefCell::new(None));
        let timer_id_slot: Rc<RefCell<Option<i32>>> = Rc::new(RefCell::new(None));
        let slot_for_promise = Rc::clone(&callback_slot);
        let id_for_promise = Rc::clone(&timer_id_slot);
        let promise = js_sys::Promise::new(&mut |resolve, _reject| {
            let cb = Closure::once(move || {
                let _ = resolve.call0(&JsValue::UNDEFINED);
            });
            if let Ok(id_val) = set_timeout.call2(
                &window,
                cb.as_ref().unchecked_ref(),
                &JsValue::from_f64(timeout_ms as f64),
            ) && let Some(id) = id_val.as_f64()
            {
                *id_for_promise.borrow_mut() = Some(id as i32);
            }
            *slot_for_promise.borrow_mut() = Some(cb);
        });
        let timer_id = *timer_id_slot.borrow();
        timer_id?;
        Some(Self {
            future: JsFuture::from(promise),
            timer_id,
            _callback: callback_slot,
        })
    }
}

impl Drop for TimeoutHandle {
    fn drop(&mut self) {
        if let Some(id) = self.timer_id.take()
            && let Some(window) = web_sys::window()
            && let Ok(clear_val) = js_sys::Reflect::get(&window, &JsValue::from_str("clearTimeout"))
            && let Ok(clear_fn) = clear_val.dyn_into::<js_sys::Function>()
        {
            let _ = clear_fn.call1(&window, &JsValue::from_f64(id as f64));
        }
    }
}

struct TimeoutRace<F> {
    work: Pin<Box<F>>,
    timer: TimeoutHandle,
    timeout_ms: i32,
}

impl<F, T> Future for TimeoutRace<F>
where
    F: Future<Output = Result<T, WebError>>,
{
    type Output = Result<T, String>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Poll::Ready(result) = self.work.as_mut().poll(cx) {
            return Poll::Ready(result.map_err(|e| e.to_string()));
        }
        if Pin::new(&mut self.timer.future).poll(cx).is_ready() {
            return Poll::Ready(Err(format!("timed out after {} ms", self.timeout_ms)));
        }
        Poll::Pending
    }
}
