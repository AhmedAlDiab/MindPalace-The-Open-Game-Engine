//! Integration tests for opt-in `GestureConfig::multi_touch` (`R26`).

use mp_runtime::{GestureConfig, GestureKind, GestureRecognizer, TouchEvent, TouchPhase};

fn ev(id: u32, phase: TouchPhase, x: f32, y: f32) -> TouchEvent {
    TouchEvent {
        pointer_id: id,
        x,
        y,
        phase,
        timestamp_us: 0,
    }
}

#[test]
fn multi_touch_allows_resting_thumb_and_drag_without_suppression() {
    let mut rec = GestureRecognizer::new(GestureConfig {
        multi_touch: true,
        ..GestureConfig::default()
    });
    rec.process(0, &[ev(0, TouchPhase::Down, 10.0, 10.0)]);
    rec.process(1, &[ev(1, TouchPhase::Down, 100.0, 100.0)]);
    rec.process(2, &[ev(1, TouchPhase::Move, 140.0, 100.0)]);
    assert!(
        rec.events()
            .iter()
            .any(|e| e.pointer_id == 1 && e.kind == GestureKind::DragStart),
        "pointer 1 should start dragging while pointer 0 rests"
    );
    rec.process(3, &[ev(1, TouchPhase::Move, 180.0, 100.0)]);
    assert!(
        rec.events()
            .iter()
            .any(|e| e.pointer_id == 1 && e.kind == GestureKind::DragMove)
    );
    rec.process(4, &[ev(1, TouchPhase::Up, 180.0, 100.0)]);
    assert!(
        rec.events()
            .iter()
            .any(|e| e.pointer_id == 1 && e.kind == GestureKind::DragEnd { cancelled: false })
    );
    rec.process(5, &[ev(0, TouchPhase::Up, 10.0, 10.0)]);
    assert!(
        rec.events()
            .iter()
            .any(|e| e.pointer_id == 0 && e.kind == GestureKind::Tap)
    );
}

#[test]
fn multi_touch_second_finger_tap_does_not_cancel_active_drag() {
    let mut rec = GestureRecognizer::new(GestureConfig {
        multi_touch: true,
        ..GestureConfig::default()
    });
    rec.process(0, &[ev(0, TouchPhase::Down, 0.0, 0.0)]);
    rec.process(1, &[ev(0, TouchPhase::Move, 30.0, 0.0)]);
    rec.process(
        2,
        &[
            ev(1, TouchPhase::Down, 200.0, 200.0),
            ev(1, TouchPhase::Up, 200.0, 200.0),
        ],
    );
    assert!(
        rec.events()
            .iter()
            .any(|e| e.pointer_id == 1 && e.kind == GestureKind::Tap)
    );
    assert!(
        !rec.events()
            .iter()
            .any(|e| matches!(e.kind, GestureKind::DragEnd { cancelled: true }))
    );
    rec.process(3, &[ev(0, TouchPhase::Move, 60.0, 0.0)]);
    assert!(
        rec.events()
            .iter()
            .any(|e| e.pointer_id == 0 && e.kind == GestureKind::DragMove)
    );
}

#[test]
fn multi_touch_fifth_pointer_increments_dropped_without_suppressing_active() {
    let mut rec = GestureRecognizer::new(GestureConfig {
        multi_touch: true,
        ..GestureConfig::default()
    });
    for id in 0..4 {
        rec.process(0, &[ev(id, TouchPhase::Down, id as f32 * 50.0, 0.0)]);
    }
    rec.process(1, &[ev(9, TouchPhase::Down, 300.0, 0.0)]);
    assert_eq!(rec.dropped(), 1);
    rec.process(2, &[ev(0, TouchPhase::Move, 40.0, 0.0)]);
    assert!(
        rec.events()
            .iter()
            .any(|e| e.pointer_id == 0 && e.kind == GestureKind::DragStart)
    );
}
