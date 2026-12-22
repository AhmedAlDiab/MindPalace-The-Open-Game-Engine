//! Default drag ownership and opt-in independent pointers (`R26`).

use mp_runtime::TouchPhase::{Cancel, Down, Move, Up};
use mp_runtime::{
    GestureConfig, GestureEvent, GestureKind, GestureRecognizer, SwipeDir4, SwipeDir8, TouchEvent,
    TouchPhase,
};

fn ev(id: u32, phase: TouchPhase, x: f32, y: f32) -> TouchEvent {
    TouchEvent {
        pointer_id: id,
        x,
        y,
        phase,
        timestamp_us: 0,
    }
}

fn owner_event(kind: GestureKind, x: f32) -> GestureEvent {
    GestureEvent {
        pointer_id: 7,
        kind,
        start: [10., 20.],
        end: [x, 20.],
    }
}

#[test]
fn default_drag_survives_muted_second_tap() {
    let mut rec = GestureRecognizer::new(GestureConfig::default());
    assert!(!rec.config().multi_touch);
    rec.process(0, &[ev(7, Down, 10., 20.), ev(7, Move, 24., 20.)]);
    assert_eq!(rec.events(), &[owner_event(GestureKind::DragStart, 24.)]);
    rec.process(1, &[ev(2, Down, 90., 40.)]);
    assert!(rec.events().is_empty());
    rec.process(2, &[ev(7, Move, 30., 20.), ev(2, Up, 90., 40.)]);
    assert_eq!(rec.events(), &[owner_event(GestureKind::DragMove, 30.)]);
    rec.process(3, &[ev(7, Move, 36., 20.), ev(7, Up, 40., 20.)]);
    assert_eq!(
        rec.events(),
        &[
            owner_event(GestureKind::DragMove, 36.),
            owner_event(GestureKind::DragEnd { cancelled: false }, 40.),
        ]
    );
}

#[test]
fn default_owner_swipes_before_end_and_mutes_remaining_pointer() {
    let mut rec = GestureRecognizer::new(GestureConfig::default());
    rec.process(
        0,
        &[
            ev(7, Down, 10., 20.),
            ev(7, Move, 24., 20.),
            ev(2, Down, 150., 40.),
            ev(7, Move, 50., 20.),
            ev(7, Up, 80., 20.),
        ],
    );
    let swipe = GestureKind::Swipe {
        dir4: SwipeDir4::Right,
        dir8: SwipeDir8::Right,
    };
    assert_eq!(
        rec.events(),
        &[
            owner_event(GestureKind::DragStart, 24.),
            owner_event(GestureKind::DragMove, 50.),
            owner_event(swipe, 80.),
            owner_event(GestureKind::DragEnd { cancelled: false }, 80.),
        ]
    );
    let held = rec.config().long_press_ticks;
    rec.process(held, &[]);
    assert!(rec.events().is_empty());
    rec.process(
        held + 1,
        &[
            ev(2, Move, 70., 40.),
            ev(2, Up, 70., 40.),
            ev(7, Down, 10., 20.),
            ev(7, Up, 10., 20.),
        ],
    );
    assert_eq!(rec.events(), &[owner_event(GestureKind::Tap, 10.)]);
}

#[test]
fn default_pre_drag_opposing_motion_stays_muted_until_last_up() {
    let mut rec = GestureRecognizer::new(GestureConfig::default());
    rec.process(
        0,
        &[
            ev(7, Down, 100., 20.),
            ev(7, Move, 96., 20.),
            ev(2, Down, 120., 20.),
            ev(7, Move, 40., 20.),
            ev(2, Move, 180., 20.),
        ],
    );
    assert!(rec.events().is_empty());
    rec.process(1, &[ev(2, Up, 180., 20.), ev(7, Move, 30., 20.)]);
    assert!(rec.events().is_empty());
    rec.process(2, &[ev(7, Up, 30., 20.)]);
    assert!(rec.events().is_empty());
    rec.process(3, &[ev(7, Down, 10., 20.), ev(7, Move, 30., 20.)]);
    assert_eq!(rec.events(), &[owner_event(GestureKind::DragStart, 30.)]);
}

#[test]
fn default_owner_cancel_ends_once_without_swipe_or_handoff() {
    let mut rec = GestureRecognizer::new(GestureConfig::default());
    rec.process(0, &[ev(7, Down, 10., 20.), ev(7, Move, 24., 20.)]);
    assert_eq!(rec.events(), &[owner_event(GestureKind::DragStart, 24.)]);
    rec.process(1, &[ev(2, Down, 90., 40.), ev(2, Move, 20., 40.)]);
    assert!(rec.events().is_empty());
    rec.process(2, &[ev(7, Cancel, 80., 20.)]);
    assert_eq!(
        rec.events(),
        &[owner_event(GestureKind::DragEnd { cancelled: true }, 80.)]
    );
    rec.process(
        3,
        &[
            ev(7, Up, 80., 20.),
            ev(2, Move, 10., 40.),
            ev(2, Up, 10., 40.),
        ],
    );
    assert!(rec.events().is_empty());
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
