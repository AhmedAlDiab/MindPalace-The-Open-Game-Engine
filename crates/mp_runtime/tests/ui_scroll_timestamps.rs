use mp_platform::SafeAreaInsets;
use mp_runtime::ui::{UiTree, WidgetEventSink, WidgetKind, WidgetSet};
use mp_runtime::{TouchEvent, TouchPhase};
use mp_schema::UiDoc;
use mp_ui::UIRect;

fn scroll(samples: usize) -> WidgetSet {
    let mut set = WidgetSet::new();
    let widget = set.push(WidgetKind::ScrollContainer, 0).unwrap();
    set.slot_mut(widget).unwrap().scroll.max_offset = 10_000.;
    let mut sink = WidgetEventSink::new();
    for i in 0..=samples {
        set.touch(
            widget,
            [0., 100. - 40. * i as f32 / samples as f32],
            UIRect::default(),
            if i == 0 {
                TouchPhase::Down
            } else {
                TouchPhase::Move
            },
            1_000 + 40_000 * i as u64 / samples as u64,
            &mut sink,
        );
    }
    set.touch(
        widget,
        [0., 60.],
        UIRect::default(),
        TouchPhase::Up,
        41_000,
        &mut sink,
    );
    set
}

#[test]
fn two_and_four_samples_produce_equal_release_inertia() {
    let mut two = scroll(2);
    let mut four = scroll(4);
    assert!((two.slot(0).unwrap().scroll.velocity - 1_000. / 60.).abs() < 1e-5);
    assert_eq!(two.slot(0).unwrap().scroll, four.slot(0).unwrap().scroll);
    for _ in 0..10 {
        two.step_scroll(1. / 60.);
        four.step_scroll(1. / 60.);
    }
    assert_eq!(two.slot(0).unwrap().scroll, four.slot(0).unwrap().scroll);
}

#[test]
fn duplicate_zero_and_backwards_timestamps_fall_back_to_delta() {
    for (down_us, move_us) in [(0, 0), (20_000, 0), (20_000, 20_000), (20_000, 10_000)] {
        let mut set = WidgetSet::new();
        let widget = set.push(WidgetKind::ScrollContainer, 0).unwrap();
        let mut sink = WidgetEventSink::new();
        set.touch(
            widget,
            [0., 100.],
            UIRect::default(),
            TouchPhase::Down,
            down_us,
            &mut sink,
        );
        set.touch(
            widget,
            [0., 90.],
            UIRect::default(),
            TouchPhase::Move,
            move_us,
            &mut sink,
        );
        assert_eq!(set.slot(widget).unwrap().scroll.velocity, 10.);
        assert_eq!(set.slot(widget).unwrap().scroll.last_us, move_us);
    }
}

#[test]
fn zero_down_timestamp_uses_positive_elapsed_time() {
    let mut set = WidgetSet::new();
    let widget = set.push(WidgetKind::ScrollContainer, 0).unwrap();
    let mut sink = WidgetEventSink::new();
    set.touch(
        widget,
        [0., 100.],
        UIRect::default(),
        TouchPhase::Down,
        0,
        &mut sink,
    );
    set.touch(
        widget,
        [0., 90.],
        UIRect::default(),
        TouchPhase::Move,
        50_000,
        &mut sink,
    );
    assert!((set.slot(widget).unwrap().scroll.velocity - 10. / 0.05 / 60.).abs() < 1e-5);
}

#[test]
fn positive_timestamp_intervals_are_clamped() {
    for (dt_us, clamped) in [(1, 1_000), (500_000, 100_000)] {
        let mut set = WidgetSet::new();
        let widget = set.push(WidgetKind::ScrollContainer, 0).unwrap();
        let mut sink = WidgetEventSink::new();
        set.touch(
            widget,
            [0., 100.],
            UIRect::default(),
            TouchPhase::Down,
            1_000,
            &mut sink,
        );
        set.touch(
            widget,
            [0., 90.],
            UIRect::default(),
            TouchPhase::Move,
            1_000 + dt_us,
            &mut sink,
        );
        assert!(
            (set.slot(widget).unwrap().scroll.velocity - 10. / (clamped as f32 * 1e-6) / 60.).abs()
                < 1e-5
        );
    }
}

#[test]
fn child_handoff_uses_original_down_timestamp() {
    let doc: UiDoc = serde_json::from_str(r#"{"root":{"type":"scroll","width":100,"height":100,"max_offset":200,"children":[{"type":"button","label":"child","width":100,"height":300}]}}"#).unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.; 2], SafeAreaInsets::ZERO);
    tree.widgets_mut().slot_mut(0).unwrap().scroll.max_offset = 200.;
    let mut sink = WidgetEventSink::new();
    for (phase, y, timestamp_us) in [
        (TouchPhase::Down, 80., 1_000),
        (TouchPhase::Move, 40., 41_000),
    ] {
        assert!(tree.apply_touch(
            TouchEvent {
                pointer_id: 0,
                x: 20.,
                y,
                phase,
                timestamp_us
            },
            &mut sink
        ));
    }
    let state = tree.widgets().slot(0).unwrap().scroll;
    assert_eq!(state.offset, 40.);
    assert_eq!(state.last_us, 41_000);
    assert!((state.velocity - 1_000. / 60.).abs() < 1e-5);
    assert!(!tree.widgets().slot(1).unwrap().button.pressed);
}
