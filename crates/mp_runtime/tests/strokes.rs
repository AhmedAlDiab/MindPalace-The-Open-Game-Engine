//! Fixed-capacity stroke capture, simplification, snapping, and target sweeps.

use mp_runtime::stroke::StrokeBuffer;
use mp_runtime::{
    GameApp, StrokeConfig, StrokeEvent, SweepShape, SweepTarget, TouchEvent, TouchPhase,
};

fn touch(pointer_id: u32, phase: TouchPhase, x: f32, y: f32) -> TouchEvent {
    TouchEvent {
        pointer_id,
        x,
        y,
        phase,
        timestamp_us: 0,
    }
}

fn buffer() -> StrokeBuffer {
    StrokeBuffer::new(StrokeConfig::default())
}

fn circle(id: u32, center: [f32; 2], radius: f32) -> SweepTarget {
    SweepTarget {
        id,
        shape: SweepShape::Circle { center, radius },
    }
}

fn aabb(id: u32, min: [f32; 2], max: [f32; 2]) -> SweepTarget {
    SweepTarget {
        id,
        shape: SweepShape::Aabb { min, max },
    }
}

fn sweeps(events: &[StrokeEvent]) -> Vec<(u32, u32)> {
    events
        .iter()
        .filter_map(|event| match event {
            StrokeEvent::Sweep {
                target_id, order, ..
            } => Some((*target_id, *order)),
            _ => None,
        })
        .collect()
}

fn ends(b: &StrokeBuffer) -> Vec<(u32, bool)> {
    b.events()
        .iter()
        .filter_map(|event| match event {
            StrokeEvent::End {
                pointer_id,
                cancelled,
                ..
            } => Some((*pointer_id, *cancelled)),
            _ => None,
        })
        .collect()
}

fn last_end(events: &[StrokeEvent]) -> (u32, u16, u16, bool) {
    match events.last() {
        Some(StrokeEvent::End {
            pointer_id,
            points,
            swept,
            cancelled,
        }) => (*pointer_id, *points, *swept, *cancelled),
        other => panic!("expected End, got {other:?}"),
    }
}

fn scene() -> &'static str {
    r#"{"name":"strokes","canvas":{"width":200,"height":200},"root_entities":[]}"#
}

#[test]
fn begin_sweep_end_reports_ordered_targets() {
    let mut b = buffer();
    let targets = [
        circle(7, [20.0, 0.0], 6.0),
        aabb(9, [40.0, -8.0], [56.0, 8.0]),
    ];
    assert_eq!(b.set_sweep_targets(&targets), 2);
    b.process(&[touch(0, TouchPhase::Down, 0.0, 0.0)]);
    b.process(&[touch(0, TouchPhase::Move, 32.0, 0.0)]);
    b.process(&[touch(0, TouchPhase::Up, 64.0, 0.0)]);
    let events = b.events();
    assert_eq!(events.len(), 4);
    assert!(matches!(
        events[0],
        StrokeEvent::Begin {
            pointer_id: 0,
            start: [0.0, 0.0]
        }
    ));
    assert_eq!(sweeps(events), [(7, 0), (9, 1)]);
    assert_eq!(last_end(events), (0, 2, 2, false));
}

#[test]
fn sweep_targets_report_in_path_order() {
    let mut b = buffer();
    b.set_sweep_targets(&[circle(2, [48.0, 0.0], 4.0), circle(1, [16.0, 0.0], 4.0)]);
    b.process(&[touch(3, TouchPhase::Down, 0.0, 0.0)]);
    b.process(&[touch(3, TouchPhase::Move, 64.0, 0.0)]);
    b.process(&[touch(3, TouchPhase::Up, 64.0, 0.0)]);
    assert_eq!(sweeps(b.events()), [(1, 0), (2, 1)]);
}

#[test]
fn swept_target_fires_once_per_stroke() {
    let mut b = buffer();
    b.set_sweep_targets(&[circle(5, [32.0, 0.0], 4.0)]);
    b.process(&[touch(0, TouchPhase::Down, 0.0, 0.0)]);
    b.process(&[touch(0, TouchPhase::Move, 32.0, 0.0)]);
    b.set_sweep_targets(&[circle(5, [32.0, 0.0], 4.0)]);
    b.process(&[touch(0, TouchPhase::Move, 64.0, 0.0)]);
    b.process(&[touch(0, TouchPhase::Up, 0.0, 0.0)]);
    assert_eq!(sweeps(b.events()).len(), 1);
}

#[test]
fn path_is_simplified_and_snapped_to_grid() {
    let mut b = StrokeBuffer::new(StrokeConfig {
        min_point_distance: 0.0,
        simplify_epsilon: 2.0,
        grid_cell: 16.0,
        grid_snap: 3.0,
    });
    b.process(&[touch(1, TouchPhase::Down, 1.0, 2.0)]);
    for step in 1..8 {
        b.process(&[touch(1, TouchPhase::Move, step as f32 * 8.0 + 0.4, 0.6)]);
    }
    b.process(&[touch(1, TouchPhase::Up, 64.4, 0.6)]);
    let path = b.path(1);
    assert_eq!(path.len(), 2);
    assert_eq!(path[0], [0.0, 0.0]);
    assert_eq!(path[1], [64.0, 0.0]);
}

#[test]
fn path_persists_after_up_and_clears_on_new_stroke() {
    let mut b = buffer();
    b.process(&[touch(2, TouchPhase::Down, 0.0, 0.0)]);
    b.process(&[touch(2, TouchPhase::Move, 40.0, 0.0)]);
    b.process(&[touch(2, TouchPhase::Up, 40.0, 0.0)]);
    assert_eq!(b.path(2).len(), 2);
    assert_eq!(b.path(2)[0], [0.0, 0.0]);
    assert_eq!(b.path(2)[1], [40.0, 0.0]);
    b.process(&[touch(2, TouchPhase::Down, 8.0, 8.0)]);
    assert!(b.path(2).is_empty());
}

#[test]
fn fifth_pointer_is_dropped() {
    let mut b = buffer();
    for id in 0..4 {
        b.process(&[touch(id, TouchPhase::Down, id as f32, 0.0)]);
    }
    let begins = |b: &StrokeBuffer| {
        b.events()
            .iter()
            .filter(|event| matches!(event, StrokeEvent::Begin { .. }))
            .count()
    };
    assert_eq!(begins(&b), 4);
    b.process(&[touch(4, TouchPhase::Down, 9.0, 9.0)]);
    assert_eq!(begins(&b), 4);
    assert_eq!(b.dropped(), 1);
}

#[test]
fn clear_emits_cancelled_end() {
    let mut b = buffer();
    b.process(&[touch(0, TouchPhase::Down, 0.0, 0.0)]);
    b.process(&[touch(1, TouchPhase::Down, 5.0, 5.0)]);
    b.clear();
    assert_eq!(ends(&b), [(0, true), (1, true)]);
    assert!(b.path(0).is_empty());
}

#[test]
fn set_sweep_targets_skips_invalid_shapes() {
    let mut b = buffer();
    let stored = b.set_sweep_targets(&[
        circle(1, [0.0, 0.0], f32::NAN),
        aabb(2, [4.0, 4.0], [2.0, 6.0]),
        circle(3, [8.0, 8.0], 2.0),
    ]);
    assert_eq!(stored, 1);
}

#[test]
fn set_stroke_config_rejects_invalid() {
    let mut b = buffer();
    let good = StrokeConfig {
        min_point_distance: 1.0,
        simplify_epsilon: 1.0,
        grid_cell: 8.0,
        grid_snap: 2.0,
    };
    assert!(b.set_config(good));
    assert_eq!(b.config(), good);
    assert!(!b.set_config(StrokeConfig {
        min_point_distance: -1.0,
        ..good
    }));
    assert_eq!(b.config(), good);
}

#[test]
fn raw_buffer_caps_without_panicking() {
    let mut b = StrokeBuffer::new(StrokeConfig {
        min_point_distance: 0.0,
        ..StrokeConfig::default()
    });
    b.process(&[touch(0, TouchPhase::Down, 0.0, 0.0)]);
    for step in 1..=200 {
        b.process(&[touch(0, TouchPhase::Move, step as f32, 0.0)]);
    }
    b.process(&[touch(0, TouchPhase::Up, 200.0, 0.0)]);
    let (_, points, _, cancelled) = last_end(b.events());
    assert!(points >= 2 && !cancelled);
}

#[test]
fn empty_path_for_unknown_pointer() {
    assert!(buffer().path(99).is_empty());
}

#[test]
fn game_app_exposes_stroke_api() {
    let scene = serde_json::from_str(scene()).unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    assert_eq!(app.set_sweep_targets(&[circle(4, [16.0, 0.0], 4.0)]), 1);
    app.push_touch_event(touch(0, TouchPhase::Down, 0.0, 0.0));
    app.step();
    assert!(matches!(app.stroke_events()[0], StrokeEvent::Begin { .. }));
    app.push_touch_event(touch(0, TouchPhase::Move, 32.0, 0.0));
    app.step();
    assert_eq!(sweeps(app.stroke_events()), [(4, 0)]);
    app.push_touch_event(touch(0, TouchPhase::Up, 32.0, 0.0));
    app.step();
    assert_eq!(last_end(app.stroke_events()), (0, 2, 1, false));
    assert_eq!(app.stroke_path(0).len(), 2);
    assert_eq!(app.stroke_path(0)[1], [32.0, 0.0]);
    assert_eq!(app.dropped_stroke_events(), 0);
}

#[test]
fn clear_buffered_touches_cancels_strokes() {
    let scene = serde_json::from_str(scene()).unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    app.push_touch_event(touch(0, TouchPhase::Down, 0.0, 0.0));
    app.step();
    app.clear_buffered_touches();
    assert!(last_end(app.stroke_events()).3);
    assert!(app.stroke_path(0).is_empty());
}

#[test]
fn cancel_phase_marks_end_cancelled() {
    let mut b = buffer();
    b.set_sweep_targets(&[circle(6, [25.5, 0.0], 1.0)]);
    b.process(&[touch(1, TouchPhase::Down, 0.0, 0.0)]);
    b.process(&[touch(1, TouchPhase::Move, 24.0, 0.0)]);
    b.process(&[touch(1, TouchPhase::Cancel, 26.5, 0.0)]);
    assert_eq!(last_end(b.events()), (1, 2, 1, true));
    assert_eq!(b.path(1).len(), 2);
    assert_eq!(b.path(1)[1], [26.5, 0.0]);
}

#[test]
fn non_finite_touches_are_ignored() {
    let mut b = buffer();
    b.set_sweep_targets(&[aabb(1, [-10.0, -10.0], [10.0, 10.0])]);
    b.process(&[touch(0, TouchPhase::Down, f32::NAN, 0.0)]);
    assert!(b.events().is_empty());
    b.process(&[touch(0, TouchPhase::Down, 0.0, 0.0)]);
    b.process(&[touch(0, TouchPhase::Move, f32::INFINITY, 0.0)]);
    b.process(&[touch(0, TouchPhase::Up, f32::NAN, 0.0)]);
    let (_, points, swept, cancelled) = last_end(b.events());
    assert_eq!((points, swept, cancelled), (1, 0, false));
}
