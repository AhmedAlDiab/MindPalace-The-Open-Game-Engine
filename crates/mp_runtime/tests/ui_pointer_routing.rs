//! HUD routing must let scene-owned gestures receive their final samples.
use mp_platform::SafeAreaInsets;
use mp_runtime::ui::{UiTree, WidgetEvent, WidgetEventSink};
use mp_runtime::{GestureConfig, GestureKind, GestureRecognizer, TouchEvent, TouchPhase};
use mp_schema::UiDoc;
use mp_ui::UIRect;

fn tree(root: &str) -> UiTree {
    let doc: UiDoc = serde_json::from_str(&format!(r#"{{"root":{root}}}"#)).unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.; 2], SafeAreaInsets::ZERO);
    tree
}

fn button() -> UiTree {
    tree(r#"{"type":"button","label":"HUD","width":100,"height":50}"#)
}

fn touch(phase: TouchPhase, x: f32, y: f32) -> TouchEvent {
    TouchEvent {
        pointer_id: 0,
        x,
        y,
        phase,
        timestamp_us: 0,
    }
}

#[test]
fn uncaptured_move_up_and_cancel_over_widget_pass_through() {
    let mut tree = button();
    let mut sink = WidgetEventSink::new();
    for phase in [TouchPhase::Move, TouchPhase::Up, TouchPhase::Cancel] {
        assert!(!tree.apply_touch(touch(phase, 20., 20.), &mut sink));
    }
    assert!(sink.is_empty());
}

#[test]
fn captured_releases_remain_owned_outside_the_widget() {
    for phase in [TouchPhase::Up, TouchPhase::Cancel] {
        let mut tree = button();
        let mut sink = WidgetEventSink::new();
        assert!(tree.apply_touch(touch(TouchPhase::Down, 20., 20.), &mut sink));
        assert!(tree.apply_touch(touch(TouchPhase::Move, 150., 150.), &mut sink));
        assert!(tree.apply_touch(touch(phase, 150., 150.), &mut sink));
        assert!(!tree.apply_touch(touch(phase, 20., 20.), &mut sink));
        assert!(sink.is_empty());
    }
    let mut tree = button();
    let mut sink = WidgetEventSink::new();
    tree.apply_touch(touch(TouchPhase::Down, 20., 20.), &mut sink);
    assert!(tree.apply_touch(touch(TouchPhase::Up, 20., 20.), &mut sink));
    assert_eq!(sink.as_slice(), &[WidgetEvent::Click { widget: 0 }]);
}

#[test]
fn modal_and_spotlight_barriers_own_uncaptured_samples() {
    let mut modal = tree(
        r#"{"type":"modal","open":true,"children":[{"type":"button","label":"OK","width":100,"height":50}]}"#,
    );
    let mut spotlight = button();
    spotlight.spotlight_mut().set(UIRect {
        x: 10.,
        y: 10.,
        width: 20.,
        height: 20.,
    });
    let mut sink = WidgetEventSink::new();
    for phase in [TouchPhase::Move, TouchPhase::Up, TouchPhase::Cancel] {
        assert!(modal.apply_touch(touch(phase, 190., 190.), &mut sink));
        assert!(modal.apply_touch(touch(phase, 20., 20.), &mut sink));
        assert!(spotlight.apply_touch(touch(phase, 50., 20.), &mut sink));
        assert!(!spotlight.apply_touch(touch(phase, 20., 20.), &mut sink));
    }
}

#[test]
fn scene_down_then_hud_release_completes_real_gestures() {
    for (start, moved, end, expected) in [
        (
            [120., 20.],
            Some([80., 20.]),
            [70., 20.],
            GestureKind::DragEnd { cancelled: false },
        ),
        (
            [150., 20.],
            None,
            [20., 20.],
            GestureKind::Swipe {
                dir4: mp_runtime::SwipeDir4::Left,
                dir8: mp_runtime::SwipeDir8::Left,
            },
        ),
        ([102., 20.], None, [98., 20.], GestureKind::Tap),
    ] {
        let mut tree = button();
        let mut sink = WidgetEventSink::new();
        let mut gestures = GestureRecognizer::new(GestureConfig::default());
        let mut samples = vec![touch(TouchPhase::Down, start[0], start[1])];
        if let Some(point) = moved {
            samples.push(touch(TouchPhase::Move, point[0], point[1]));
        }
        samples.push(touch(TouchPhase::Up, end[0], end[1]));
        for (tick, event) in samples.into_iter().enumerate() {
            assert!(!tree.apply_touch(event, &mut sink));
            gestures.process(tick as u64, &[event]);
        }
        assert!(gestures.events().iter().any(|event| event.kind == expected));
        gestures.process(100, &[]);
        assert!(
            gestures.events().is_empty(),
            "released pointer must not long-press"
        );
        assert!(sink.is_empty());
    }
}
