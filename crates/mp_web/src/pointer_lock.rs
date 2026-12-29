//! Browser Pointer Lock API interop and relative mouse-motion listeners.

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Function, Promise, Reflect};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Document, Event, HtmlCanvasElement, MouseEvent, Window};

use crate::error::WebError;
use crate::input::InputState;
use crate::pointer_lock_core::PointerLockAction;

/// Request pointer lock on `canvas` without panicking on browser rejection.
pub(crate) fn request_pointer_lock(canvas: &HtmlCanvasElement) {
    let canvas_val: &JsValue = canvas.as_ref();
    let Ok(func_val) = Reflect::get(canvas_val, &JsValue::from_str("requestPointerLock")) else {
        return;
    };
    let Ok(func) = func_val.dyn_into::<Function>() else {
        return;
    };
    if let Ok(ret) = func.call0(canvas_val)
        && ret.is_instance_of::<Promise>()
    {
        let promise: Promise = ret.unchecked_into();
        spawn_local(async move {
            let _ = JsFuture::from(promise).await;
        });
    }
}

/// Exit pointer lock on `window.document` if supported and currently locked.
pub(crate) fn exit_pointer_lock(window: &Window) {
    let Some(document) = window.document() else {
        return;
    };
    let doc_val: &JsValue = document.as_ref();
    let Ok(func_val) = Reflect::get(doc_val, &JsValue::from_str("exitPointerLock")) else {
        return;
    };
    let Ok(func) = func_val.dyn_into::<Function>() else {
        return;
    };
    let _ = func.call0(doc_val);
}

/// Return `true` when `document.pointerLockElement === canvas`.
pub(crate) fn is_canvas_locked(window: &Window, canvas: &HtmlCanvasElement) -> bool {
    let Some(document) = window.document() else {
        return false;
    };
    let doc_val: &JsValue = document.as_ref();
    let canvas_val: &JsValue = canvas.as_ref();
    let Ok(locked) = Reflect::get(doc_val, &JsValue::from_str("pointerLockElement")) else {
        return false;
    };
    !locked.is_null() && !locked.is_undefined() && locked == *canvas_val
}

/// Apply any change in `app.pointer_lock_requested()` safely on `wasm32`.
pub(crate) fn sync_request(
    window: &Window,
    canvas: &HtmlCanvasElement,
    input_state: &Rc<RefCell<InputState>>,
    requested: bool,
) {
    let action = input_state.borrow_mut().look.set_requested(requested);
    match action {
        PointerLockAction::None => {}
        PointerLockAction::Request => request_pointer_lock(canvas),
        PointerLockAction::Exit => exit_pointer_lock(window),
    }
}

/// Drain pending mouse deltas & lock state into `app` and apply lock transitions.
pub(crate) fn sync_frame(
    window: &Window,
    canvas: &HtmlCanvasElement,
    input_state: &Rc<RefCell<InputState>>,
    app: &mut mp_runtime::GameApp,
) {
    let (delta, locked) = {
        let mut input = input_state.borrow_mut();
        (input.look.take_delta(), input.look.is_locked())
    };
    app.set_pointer_locked(locked);
    if delta != [0.0, 0.0] {
        app.on_mouse_delta(delta[0], delta[1]);
    }
    sync_request(window, canvas, input_state, app.pointer_lock_requested());
}

/// Owns `mousemove`, `pointerlockchange`, and `pointerlockerror` listeners.
pub(crate) struct LookListeners {
    window: Window,
    document: Option<Document>,
    mousemove: Closure<dyn FnMut(MouseEvent)>,
    lockchange: Option<Closure<dyn FnMut(Event)>>,
    lockerror: Option<Closure<dyn FnMut(Event)>>,
}

impl LookListeners {
    pub(crate) fn new(
        window: &Window,
        canvas: &HtmlCanvasElement,
        state: Rc<RefCell<InputState>>,
    ) -> Result<Self, WebError> {
        let move_state = Rc::clone(&state);
        let mousemove = Closure::<dyn FnMut(MouseEvent)>::new(move |event: MouseEvent| {
            move_state
                .borrow_mut()
                .look
                .on_mouse_move(event.movement_x() as f32, event.movement_y() as f32);
        });
        window
            .add_event_listener_with_callback("mousemove", mousemove.as_ref().unchecked_ref())
            .map_err(|error| {
                WebError::new(format!(
                    "could not listen for mousemove: {}",
                    crate::dom::js_error(&error)
                ))
            })?;
        let document = window.document();
        let (lockchange, lockerror) = if let Some(doc) = &document {
            let change_win = window.clone();
            let change_canvas = canvas.clone();
            let change_state = Rc::clone(&state);
            let change = Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                let locked = is_canvas_locked(&change_win, &change_canvas);
                change_state.borrow_mut().look.set_locked(locked);
            });
            let _ = doc.add_event_listener_with_callback(
                "pointerlockchange",
                change.as_ref().unchecked_ref(),
            );
            let err_state = Rc::clone(&state);
            let err = Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                err_state.borrow_mut().look.set_locked(false);
            });
            let _ = doc
                .add_event_listener_with_callback("pointerlockerror", err.as_ref().unchecked_ref());
            (Some(change), Some(err))
        } else {
            (None, None)
        };
        Ok(Self {
            window: window.clone(),
            document,
            mousemove,
            lockchange,
            lockerror,
        })
    }
}

impl Drop for LookListeners {
    fn drop(&mut self) {
        let _ = self.window.remove_event_listener_with_callback(
            "mousemove",
            self.mousemove.as_ref().unchecked_ref(),
        );
        if let Some(doc) = &self.document {
            if let Some(cb) = &self.lockchange {
                let _ = doc.remove_event_listener_with_callback(
                    "pointerlockchange",
                    cb.as_ref().unchecked_ref(),
                );
            }
            if let Some(cb) = &self.lockerror {
                let _ = doc.remove_event_listener_with_callback(
                    "pointerlockerror",
                    cb.as_ref().unchecked_ref(),
                );
            }
        }
    }
}
