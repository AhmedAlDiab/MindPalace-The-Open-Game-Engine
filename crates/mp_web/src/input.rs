//! Browser pointer input queue and canvas coordinate mapping.
//!
//! `Window`, `HtmlCanvasElement`, and `Closure` are neither `Send` nor `Sync`,
//! so DOM handles stay on the browser main thread in `InputBindings` instead of
//! living inside `BrowserPlatform`, which is shared as a `Send + Sync` service.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use mp_render_2d::ViewportRect;
use mp_runtime::{TouchEvent, TouchPhase};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{HtmlCanvasElement, PointerEvent, Window};

use crate::error::WebError;

const MAX_PENDING: usize = 256;

/// Layout state used to convert canvas physical pixels into logical touches.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CanvasMapping {
    pub physical: [u32; 2],
    pub viewport: ViewportRect,
    pub canvas_size: [f32; 2],
}

impl CanvasMapping {
    pub(crate) fn new(physical: [u32; 2], viewport: ViewportRect, canvas_size: [f32; 2]) -> Self {
        Self {
            physical,
            viewport,
            canvas_size,
        }
    }

    /// Map a canvas-local physical pixel point through the letterboxed viewport.
    ///
    /// Coordinates outside the content rectangle are clamped into the logical
    /// canvas; invalid or non-finite geometry yields `None`.
    pub(crate) fn map_physical(&self, x: f32, y: f32) -> Option<[f32; 2]> {
        if !self.valid() || !x.is_finite() || !y.is_finite() {
            return None;
        }
        let x = (x - self.viewport.x) / self.viewport.width * self.canvas_size[0];
        let y = (y - self.viewport.y) / self.viewport.height * self.canvas_size[1];
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        Some([
            x.clamp(0.0, self.canvas_size[0]),
            y.clamp(0.0, self.canvas_size[1]),
        ])
    }

    fn valid(&self) -> bool {
        self.physical[0] > 0
            && self.physical[1] > 0
            && self.viewport.x.is_finite()
            && self.viewport.y.is_finite()
            && self.viewport.width.is_finite()
            && self.viewport.height.is_finite()
            && self.viewport.width > 0.0
            && self.viewport.height > 0.0
            && self.canvas_size[0].is_finite()
            && self.canvas_size[1].is_finite()
            && self.canvas_size[0] > 0.0
            && self.canvas_size[1] > 0.0
    }
}

#[derive(Clone, Copy, Debug)]
struct RawPointer {
    pointer_id: u32,
    phase: TouchPhase,
    physical: [f32; 2],
    backing_size: [u32; 2],
    timestamp_us: u64,
}

/// Bounded pending touch queue and the set of active pointer ids.
#[derive(Default)]
pub(crate) struct InputState {
    pending: VecDeque<RawPointer>,
    active: HashSet<u32>,
}

impl InputState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Drain pending events, mapping them into logical canvas touch samples.
    pub(crate) fn take_touches(&mut self, mapping: &CanvasMapping) -> Vec<TouchEvent> {
        let mut touches = Vec::with_capacity(self.pending.len());
        for raw in self.pending.drain(..) {
            let [mut px, mut py] = raw.physical;
            if raw.backing_size[0] > 0
                && raw.backing_size[1] > 0
                && raw.backing_size != mapping.physical
            {
                px = px * mapping.physical[0] as f32 / raw.backing_size[0] as f32;
                py = py * mapping.physical[1] as f32 / raw.backing_size[1] as f32;
            }
            if let Some([x, y]) = mapping.map_physical(px, py) {
                touches.push(TouchEvent {
                    pointer_id: raw.pointer_id,
                    x,
                    y,
                    phase: raw.phase,
                    timestamp_us: raw.timestamp_us,
                });
            }
        }
        touches
    }

    fn push(&mut self, raw: RawPointer) {
        if self.pending.len() >= MAX_PENDING {
            let is_terminal = matches!(raw.phase, TouchPhase::Up | TouchPhase::Cancel);
            if let Some(pos) = self
                .pending
                .iter()
                .position(|item| matches!(item.phase, TouchPhase::Move))
            {
                self.pending.remove(pos);
            } else if !is_terminal {
                self.pending.pop_front();
            }
        }
        self.pending.push_back(raw);
    }

    fn pointer_down(&mut self, raw: RawPointer) {
        self.active.insert(raw.pointer_id);
        self.push(raw);
    }

    fn pointer_move(&mut self, raw: RawPointer) {
        if self.active.contains(&raw.pointer_id) {
            self.push(raw);
        }
    }

    fn pointer_up(&mut self, raw: RawPointer) {
        if self.active.remove(&raw.pointer_id) {
            self.push(raw);
        }
    }

    fn pointer_cancel(&mut self, raw: RawPointer) {
        if self.active.remove(&raw.pointer_id) {
            self.push(raw);
        }
    }
}

type PointerClosure = Closure<dyn FnMut(PointerEvent)>;

#[derive(Clone, Copy, Debug)]
enum ListenerTarget {
    Window,
    Canvas,
}

/// Canvas and window pointer listeners that remove themselves on `Drop`.
pub(crate) struct InputBindings {
    window: Window,
    canvas: HtmlCanvasElement,
    listeners: Vec<(&'static str, ListenerTarget, PointerClosure)>,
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
            listeners: Vec::with_capacity(4),
        };
        let down = listener(canvas, &state, TouchPhase::Down, Some(unlock_audio));
        bindings.listen(ListenerTarget::Canvas, "pointerdown", down)?;
        let moved = listener(canvas, &state, TouchPhase::Move, None);
        bindings.listen(ListenerTarget::Window, "pointermove", moved)?;
        let up = listener(canvas, &state, TouchPhase::Up, None);
        bindings.listen(ListenerTarget::Window, "pointerup", up)?;
        let cancel = listener(canvas, &state, TouchPhase::Cancel, None);
        bindings.listen(ListenerTarget::Window, "pointercancel", cancel)?;
        Ok(bindings)
    }

    fn listen(
        &mut self,
        target: ListenerTarget,
        name: &'static str,
        closure: PointerClosure,
    ) -> Result<(), WebError> {
        let callback: &js_sys::Function = closure.as_ref().unchecked_ref();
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
            let callback: &js_sys::Function = closure.as_ref().unchecked_ref();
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
    let backing_width = f64::from(canvas.width());
    let backing_height = f64::from(canvas.height());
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
        phase,
        physical: [x as f32, y as f32],
        backing_size: [canvas.width(), canvas.height()],
        timestamp_us,
    })
}
