//! DOM pointer event coordinate normalization into `RawPointer`.

use std::cell::RefCell;
use std::rc::Rc;

use mp_runtime::TouchPhase;
use wasm_bindgen::closure::Closure;
use web_sys::{Event, HtmlCanvasElement, KeyboardEvent, PointerEvent};

use super::{EventClosure, InputState, KeyClosure, PointerClosure};
use crate::input_core::{PointerPhase, RawPointer};

pub(crate) fn to_core_phase(phase: TouchPhase) -> PointerPhase {
    match phase {
        TouchPhase::Down => PointerPhase::Down,
        TouchPhase::Move => PointerPhase::Move,
        TouchPhase::Up => PointerPhase::Up,
        TouchPhase::Cancel => PointerPhase::Cancel,
    }
}

pub(crate) fn from_core_phase(phase: PointerPhase) -> TouchPhase {
    match phase {
        PointerPhase::Down => TouchPhase::Down,
        PointerPhase::Move => TouchPhase::Move,
        PointerPhase::Up => TouchPhase::Up,
        PointerPhase::Cancel => TouchPhase::Cancel,
    }
}

pub(crate) fn raw_event(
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
        is_primary: event.is_primary(),
    })
}

pub(super) fn key_listener(
    state: &Rc<RefCell<InputState>>,
    down: bool,
    before: Option<Rc<dyn Fn()>>,
) -> KeyClosure {
    let state = Rc::clone(state);
    Closure::<dyn FnMut(KeyboardEvent)>::new(move |event: KeyboardEvent| {
        if let Some(before) = before.as_ref() {
            before();
        }
        let code = event.code();
        let mut state = state.borrow_mut();
        if down {
            state.key_down(&code);
        } else {
            state.key_up(&code);
        }
    })
}

pub(super) fn blur_listener(state: &Rc<RefCell<InputState>>) -> EventClosure {
    let state = Rc::clone(state);
    Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
        state.borrow_mut().blur();
    })
}

pub(super) fn wheel_listener(state: &Rc<RefCell<InputState>>) -> EventClosure {
    let state = Rc::clone(state);
    Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let mode = js_sys::Reflect::get(&event, &wasm_bindgen::JsValue::from_str("deltaMode"))
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let scale = match mode as i32 {
            1 => 16.0,
            2 => 480.0,
            _ => 1.0,
        };
        let dx = js_sys::Reflect::get(&event, &wasm_bindgen::JsValue::from_str("deltaX"))
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            * scale;
        let dy = js_sys::Reflect::get(&event, &wasm_bindgen::JsValue::from_str("deltaY"))
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            * scale;
        if dx.is_finite() && dy.is_finite() {
            state.borrow_mut().push_wheel(dx as f32, dy as f32);
        }
    })
}

pub(super) fn leave_listener(state: &Rc<RefCell<InputState>>) -> EventClosure {
    let state = Rc::clone(state);
    Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
        state.borrow_mut().pointer_leave();
    })
}

pub(super) fn listener(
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
