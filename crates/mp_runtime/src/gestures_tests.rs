use super::*;
use crate::{TouchEvent, TouchPhase};

fn event(id: u32, phase: TouchPhase, x: f32, y: f32) -> TouchEvent {
    TouchEvent {
        pointer_id: id,
        x,
        y,
        phase,
        timestamp_us: 0,
    }
}

#[test]
fn crossing_drag_slop_then_returning_inside_tap_slop_never_taps() {
    let mut recognizer = GestureRecognizer::new(GestureConfig {
        drag_start_distance: 12.0,
        tap_max_distance: 16.0,
        ..GestureConfig::default()
    });
    recognizer.process(0, &[event(0, TouchPhase::Down, 0.0, 0.0)]);
    recognizer.process(1, &[event(0, TouchPhase::Move, 20.0, 0.0)]);
    assert_eq!(recognizer.events().len(), 1);
    assert_eq!(recognizer.events()[0].kind, GestureKind::DragStart);
    recognizer.process(2, &[event(0, TouchPhase::Move, 4.0, 0.0)]);
    assert_eq!(recognizer.events()[0].kind, GestureKind::DragMove);
    recognizer.process(3, &[event(0, TouchPhase::Up, 4.0, 0.0)]);
    assert!(
        recognizer
            .events()
            .iter()
            .all(|event| !matches!(event.kind, GestureKind::Tap))
    );
}

#[test]
fn release_past_drag_slop_without_move_never_taps() {
    let mut recognizer = GestureRecognizer::new(GestureConfig {
        drag_start_distance: 12.0,
        tap_max_distance: 32.0,
        swipe_min_distance: 100.0,
        ..GestureConfig::default()
    });
    recognizer.process(0, &[event(0, TouchPhase::Down, 0.0, 0.0)]);
    recognizer.process(1, &[event(0, TouchPhase::Up, 20.0, 0.0)]);
    assert!(
        recognizer
            .events()
            .iter()
            .all(|event| !matches!(event.kind, GestureKind::Tap))
    );
}

#[test]
fn suppressed_pointer_crossing_slop_never_recovers_a_tap() {
    let mut recognizer = GestureRecognizer::new(GestureConfig::default());
    recognizer.process(0, &[event(0, TouchPhase::Down, 0.0, 0.0)]);
    recognizer.process(1, &[event(0, TouchPhase::Move, 20.0, 0.0)]);
    assert_eq!(recognizer.events()[0].kind, GestureKind::DragStart);
    recognizer.process(2, &[event(1, TouchPhase::Down, 5.0, 5.0)]);
    assert!(recognizer.events().is_empty());
    recognizer.process(3, &[event(1, TouchPhase::Move, 40.0, 5.0)]);
    assert!(recognizer.events().is_empty());
    recognizer.process(4, &[event(1, TouchPhase::Move, 6.0, 5.0)]);
    assert!(recognizer.events().is_empty());
    recognizer.process(5, &[event(1, TouchPhase::Up, 6.0, 5.0)]);
    assert!(
        recognizer
            .events()
            .iter()
            .all(|event| !matches!(event.kind, GestureKind::Tap))
    );
}

#[test]
fn drag_start_uses_press_origin_and_current_position() {
    let mut recognizer = GestureRecognizer::new(GestureConfig::default());
    recognizer.process(0, &[event(3, TouchPhase::Down, 10.0, 20.0)]);
    recognizer.process(1, &[event(3, TouchPhase::Move, 35.0, 22.0)]);
    assert_eq!(
        recognizer.events(),
        &[GestureEvent {
            pointer_id: 3,
            kind: GestureKind::DragStart,
            start: [10.0, 20.0],
            end: [35.0, 22.0],
        }]
    );
}

#[test]
fn sub_slop_release_still_taps() {
    let mut recognizer = GestureRecognizer::new(GestureConfig::default());
    recognizer.process(0, &[event(2, TouchPhase::Down, 50.0, 50.0)]);
    recognizer.process(1, &[event(2, TouchPhase::Move, 56.0, 50.0)]);
    assert!(recognizer.events().is_empty());
    recognizer.process(2, &[event(2, TouchPhase::Up, 56.0, 50.0)]);
    assert_eq!(recognizer.events().len(), 1);
    assert_eq!(recognizer.events()[0].kind, GestureKind::Tap);
}
