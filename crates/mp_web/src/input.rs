//! Browser pointer input queue and canvas coordinate mapping.
//!
//! `Window`, `HtmlCanvasElement`, and `Closure` are neither `Send` nor `Sync`,
//! so DOM handles stay on the browser main thread in `InputBindings` instead of
//! living inside `BrowserPlatform`, which is shared as a `Send + Sync` service.

use std::cell::RefCell;
use std::rc::Rc;

use mp_render_2d::ViewportRect;
use mp_runtime::{TouchEvent, TouchPhase};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{Event, HtmlCanvasElement, KeyboardEvent, PointerEvent, Window};

#[path = "input_raw.rs"]
mod raw;

use crate::error::WebError;
use crate::input_core::{CanvasMapping as CoreMapping, PointerQueue, RawPointer, ViewportBox};
use crate::keyboard_core::{KeyAction, KeyQueue};
use crate::pointer_lock_core::PointerLookInput;
use raw::{blur_listener, from_core_phase, key_listener, leave_listener, listener, wheel_listener};

/// Layout state used to convert canvas physical pixels into logical touches.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CanvasMapping(CoreMapping);

impl CanvasMapping {
    pub(crate) fn new(physical: [u32; 2], viewport: ViewportRect, canvas_size: [f32; 2]) -> Self {
        Self(CoreMapping::new(
            physical,
            ViewportBox {
                x: viewport.x,
                y: viewport.y,
                width: viewport.width,
                height: viewport.height,
            },
            canvas_size,
        ))
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn map_physical(&self, x: f32, y: f32) -> Option<[f32; 2]> {
        self.0.map_physical(x, y)
    }
}

/// Bounded pending touch queue, keyboard/blur queue, and relative mouse-look state.
#[derive(Default)]
pub(crate) struct InputState {
    pointers: PointerQueue,
    keys: KeyQueue,
    wheel: [f32; 2],
    pub(crate) look: PointerLookInput,
}

impl InputState {
    pub(crate) fn new() -> Self {
        Self {
            pointers: PointerQueue::new(),
            keys: KeyQueue::new(),
            wheel: [0.0, 0.0],
            look: PointerLookInput::new(),
        }
    }

    /// Drain pending events, mapping them with each event's recorded backing size.
    pub(crate) fn take_touches(&mut self, mapping: &CanvasMapping) -> Vec<TouchEvent> {
        self.pointers
            .drain_mapped(&mapping.0)
            .into_iter()
            .map(|touch| TouchEvent {
                pointer_id: touch.pointer_id,
                x: touch.x,
                y: touch.y,
                phase: from_core_phase(touch.phase),
                timestamp_us: touch.timestamp_us,
            })
            .collect()
    }

    /// Drain pending hover cursor update (`Some(Some([x, y]))` or `Some(None)` on leave/blur).
    pub(crate) fn take_cursor(&mut self, mapping: &CanvasMapping) -> Option<Option<[f32; 2]>> {
        self.pointers.take_cursor(&mapping.0)
    }

    /// Drain pending keyboard and blur actions in FIFO order.
    pub(crate) fn take_key_actions(&mut self) -> Vec<KeyAction> {
        self.keys.drain()
    }

    /// Accumulate a normalized browser wheel delta (`[dx, dy]` in logical pixels).
    pub(crate) fn push_wheel(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let next_x = self.wheel[0] + dx;
        let next_y = self.wheel[1] + dy;
        if next_x.is_finite() && next_y.is_finite() {
            self.wheel = [next_x, next_y];
        }
    }

    /// Drain accumulated wheel delta since the previous frame.
    pub(crate) fn take_wheel(&mut self) -> [f32; 2] {
        std::mem::replace(&mut self.wheel, [0.0, 0.0])
    }

    fn pointer_leave(&mut self) {
        self.pointers.cursor_leave();
    }

    fn pointer_down(&mut self, raw: RawPointer) {
        self.pointers.pointer_down(raw);
    }

    fn pointer_move(&mut self, raw: RawPointer) {
        self.pointers.pointer_move(raw);
    }

    fn pointer_up(&mut self, raw: RawPointer) {
        self.pointers.pointer_up(raw);
    }

    fn pointer_cancel(&mut self, raw: RawPointer) {
        self.pointers.pointer_cancel(raw);
    }

    fn key_down(&mut self, code: &str) {
        self.keys.push_down(code);
    }

    fn key_up(&mut self, code: &str) {
        self.keys.push_up(code);
    }

    fn blur(&mut self) {
        self.pointers.cancel_all();
        self.keys.push_blur();
        self.wheel = [0.0, 0.0];
        self.look.on_blur_or_hidden();
    }
}

type PointerClosure = Closure<dyn FnMut(PointerEvent)>;
type KeyClosure = Closure<dyn FnMut(KeyboardEvent)>;
type EventClosure = Closure<dyn FnMut(Event)>;

enum AnyClosure {
    Pointer(PointerClosure),
    Key(KeyClosure),
    Event(EventClosure),
}

impl AnyClosure {
    fn as_function(&self) -> &js_sys::Function {
        match self {
            Self::Pointer(c) => c.as_ref().unchecked_ref(),
            Self::Key(c) => c.as_ref().unchecked_ref(),
            Self::Event(c) => c.as_ref().unchecked_ref(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum ListenerTarget {
    Window,
    Canvas,
}

/// Canvas and window pointer/keyboard/blur listeners that remove themselves on `Drop`.
pub(crate) struct InputBindings {
    window: Window,
    canvas: HtmlCanvasElement,
    listeners: Vec<(&'static str, ListenerTarget, AnyClosure)>,
}

impl InputBindings {
    pub(crate) fn new(
        window: &Window,
        canvas: &HtmlCanvasElement,
        state: Rc<RefCell<InputState>>,
        unlock_audio: Rc<dyn Fn()>,
    ) -> Result<Self, WebError> {
        let mut bindings = Self {
            window: window.clone(),
            canvas: canvas.clone(),
            listeners: Vec::with_capacity(7),
        };
        let down = listener(
            canvas,
            &state,
            TouchPhase::Down,
            Some(Rc::clone(&unlock_audio)),
        );
        bindings.listen(
            ListenerTarget::Canvas,
            "pointerdown",
            AnyClosure::Pointer(down),
        )?;
        let moved = listener(canvas, &state, TouchPhase::Move, None);
        bindings.listen(
            ListenerTarget::Window,
            "pointermove",
            AnyClosure::Pointer(moved),
        )?;
        let up = listener(canvas, &state, TouchPhase::Up, None);
        bindings.listen(ListenerTarget::Window, "pointerup", AnyClosure::Pointer(up))?;
        let cancel = listener(canvas, &state, TouchPhase::Cancel, None);
        bindings.listen(
            ListenerTarget::Window,
            "pointercancel",
            AnyClosure::Pointer(cancel),
        )?;
        let key_down = key_listener(&state, true, Some(unlock_audio));
        bindings.listen(ListenerTarget::Window, "keydown", AnyClosure::Key(key_down))?;
        let key_up = key_listener(&state, false, None);
        bindings.listen(ListenerTarget::Window, "keyup", AnyClosure::Key(key_up))?;
        let blur = blur_listener(&state);
        bindings.listen(ListenerTarget::Window, "blur", AnyClosure::Event(blur))?;
        let leave = leave_listener(&state);
        bindings.listen(
            ListenerTarget::Canvas,
            "pointerleave",
            AnyClosure::Event(leave),
        )?;
        let wheel = wheel_listener(&state);
        bindings.listen_passive(ListenerTarget::Canvas, "wheel", AnyClosure::Event(wheel))?;
        Ok(bindings)
    }

    fn listen_passive(
        &mut self,
        target: ListenerTarget,
        name: &'static str,
        closure: AnyClosure,
    ) -> Result<(), WebError> {
        let callback = closure.as_function();
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(
            &options,
            &wasm_bindgen::JsValue::from_str("passive"),
            &wasm_bindgen::JsValue::TRUE,
        );
        let event_target: &wasm_bindgen::JsValue = match target {
            ListenerTarget::Window => self.window.as_ref(),
            ListenerTarget::Canvas => self.canvas.as_ref(),
        };
        let add = js_sys::Reflect::get(
            event_target,
            &wasm_bindgen::JsValue::from_str("addEventListener"),
        )
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok());
        let result = match add {
            Some(func) => func.call3(
                event_target,
                &wasm_bindgen::JsValue::from_str(name),
                callback,
                options.as_ref(),
            ),
            None => return self.listen(target, name, closure),
        };
        result.map_err(|error| {
            WebError::new(format!(
                "could not listen for {name}: {}",
                crate::dom::js_error(&error)
            ))
        })?;
        self.listeners.push((name, target, closure));
        Ok(())
    }

    fn listen(
        &mut self,
        target: ListenerTarget,
        name: &'static str,
        closure: AnyClosure,
    ) -> Result<(), WebError> {
        let callback = closure.as_function();
        let result = match target {
            ListenerTarget::Window => self.window.add_event_listener_with_callback(name, callback),
            ListenerTarget::Canvas => self.canvas.add_event_listener_with_callback(name, callback),
        };
        result.map_err(|error| {
            WebError::new(format!(
                "could not listen for {name}: {}",
                crate::dom::js_error(&error)
            ))
        })?;
        self.listeners.push((name, target, closure));
        Ok(())
    }
}

impl Drop for InputBindings {
    fn drop(&mut self) {
        for (name, target, closure) in self.listeners.drain(..) {
            let callback = closure.as_function();
            match target {
                ListenerTarget::Window => {
                    let _ = self
                        .window
                        .remove_event_listener_with_callback(name, callback);
                }
                ListenerTarget::Canvas => {
                    let _ = self
                        .canvas
                        .remove_event_listener_with_callback(name, callback);
                }
            }
        }
    }
}
