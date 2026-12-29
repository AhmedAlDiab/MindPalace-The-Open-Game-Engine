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

use crate::error::WebError;
use crate::input_core::{
    CanvasMapping as CoreMapping, PointerPhase, PointerQueue, RawPointer, ViewportBox,
};
use crate::keyboard_core::{KeyAction, KeyQueue};

fn to_core_phase(phase: TouchPhase) -> PointerPhase {
    match phase {
        TouchPhase::Down => PointerPhase::Down,
        TouchPhase::Move => PointerPhase::Move,
        TouchPhase::Up => PointerPhase::Up,
        TouchPhase::Cancel => PointerPhase::Cancel,
    }
}

fn from_core_phase(phase: PointerPhase) -> TouchPhase {
    match phase {
        PointerPhase::Down => TouchPhase::Down,
        PointerPhase::Move => TouchPhase::Move,
        PointerPhase::Up => TouchPhase::Up,
        PointerPhase::Cancel => TouchPhase::Cancel,
    }
}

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

/// Bounded pending touch queue and keyboard/blur queue.
#[derive(Default)]
pub(crate) struct InputState {
    pointers: PointerQueue,
    keys: KeyQueue,
}

impl InputState {
    pub(crate) fn new() -> Self {
        Self {
            pointers: PointerQueue::new(),
            keys: KeyQueue::new(),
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

    /// Drain pending keyboard and blur actions in FIFO order.
    pub(crate) fn take_key_actions(&mut self) -> Vec<KeyAction> {
        self.keys.drain()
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
        self.keys.push_blur();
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
        let down = listener(canvas, &state, TouchPhase::Down, Some(unlock_audio));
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
        let key_down = key_listener(&state, true);
        bindings.listen(ListenerTarget::Window, "keydown", AnyClosure::Key(key_down))?;
        let key_up = key_listener(&state, false);
        bindings.listen(ListenerTarget::Window, "keyup", AnyClosure::Key(key_up))?;
        let blur = blur_listener(&state);
        bindings.listen(ListenerTarget::Window, "blur", AnyClosure::Event(blur))?;
        Ok(bindings)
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

fn key_listener(state: &Rc<RefCell<InputState>>, down: bool) -> KeyClosure {
    let state = Rc::clone(state);
    Closure::<dyn FnMut(KeyboardEvent)>::new(move |event: KeyboardEvent| {
        let code = event.code();
        let mut state = state.borrow_mut();
        if down {
            state.key_down(&code);
        } else {
            state.key_up(&code);
        }
    })
}

fn blur_listener(state: &Rc<RefCell<InputState>>) -> EventClosure {
    let state = Rc::clone(state);
    Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
        state.borrow_mut().blur();
    })
}

fn listener(
    canvas: &HtmlCanvasElement,
    state: &Rc<RefCell<InputState>>,
    phase: TouchPhase,
    before: Option<Rc<dyn Fn()>>,
) -> PointerClosure {
    let canvas = canvas.clone();
    let state = Rc::clone(state);
    Closure::<dyn FnMut(PointerEvent)>::new(move |event: PointerEvent| {
        if let Some(before) = before.as_ref() {
            before();
        }
        if let Some(raw) = raw_event(&event, &canvas, phase) {
            let mut state = state.borrow_mut();
            match phase {
                TouchPhase::Down => state.pointer_down(raw),
                TouchPhase::Move => state.pointer_move(raw),
                TouchPhase::Up => state.pointer_up(raw),
                TouchPhase::Cancel => state.pointer_cancel(raw),
            }
        }
    })
}

fn raw_event(
    event: &PointerEvent,
    canvas: &HtmlCanvasElement,
    phase: TouchPhase,
) -> Option<RawPointer> {
    let pointer_id = u32::try_from(event.pointer_id()).ok()?;
    let rect = crate::dom::element_rect(canvas)?;
    let backing_w = canvas.width();
    let backing_h = canvas.height();
    let backing_width = f64::from(backing_w);
    let backing_height = f64::from(backing_h);
    let client_x = f64::from(event.client_x());
    let client_y = f64::from(event.client_y());
    if !client_x.is_finite()
        || !client_y.is_finite()
        || !rect.iter().all(|value| value.is_finite())
        || rect[2] <= 0.0
        || rect[3] <= 0.0
        || backing_width <= 0.0
        || backing_height <= 0.0
    {
        return None;
    }
    let x = (client_x - rect[0]) * backing_width / rect[2];
    let y = (client_y - rect[1]) * backing_height / rect[3];
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let stamp = event.time_stamp();
    let timestamp_us = if stamp.is_finite() && stamp > 0.0 {
        (stamp * 1000.0).min(u64::MAX as f64) as u64
    } else {
        0
    };
    Some(RawPointer {
        pointer_id,
        phase: to_core_phase(phase),
        physical: [x as f32, y as f32],
        backing_size: [backing_w, backing_h],
        timestamp_us,
    })
}
