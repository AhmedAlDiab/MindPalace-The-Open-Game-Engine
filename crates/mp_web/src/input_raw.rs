//! DOM pointer event coordinate normalization into `RawPointer`.

use mp_runtime::TouchPhase;
use web_sys::{HtmlCanvasElement, PointerEvent};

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
    })
}
