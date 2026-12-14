//! Widget-table tests, kept in their own file to keep `set.rs` small.

use super::*;

fn rect() -> UIRect {
    UIRect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
    }
}

#[test]
fn button_clicks_only_when_released_inside() {
    let mut set = WidgetSet::new();
    let mut sink = WidgetEventSink::new();
    let button = set.push(WidgetKind::Button, 1).unwrap();
    assert!(set.touch(button, [10.0, 10.0], rect(), TouchPhase::Down, 0, &mut sink));
    assert!(set.touch(button, [10.0, 10.0], rect(), TouchPhase::Up, 0, &mut sink));
    assert_eq!(sink.get(0), Some(WidgetEvent::Click { widget: button }));

    sink.clear();
    set.touch(button, [10.0, 10.0], rect(), TouchPhase::Down, 0, &mut sink);
    set.touch(button, [500.0, 10.0], rect(), TouchPhase::Up, 0, &mut sink);
    assert!(sink.is_empty());
}

#[test]
fn toggle_flips_once_per_release() {
    let mut set = WidgetSet::new();
    let mut sink = WidgetEventSink::new();
    let toggle = set.push(WidgetKind::Toggle, 1).unwrap();
    set.touch(toggle, [5.0, 5.0], rect(), TouchPhase::Up, 0, &mut sink);
    assert!(sink.is_empty());
    set.touch(toggle, [500.0, 5.0], rect(), TouchPhase::Down, 0, &mut sink);
    set.touch(toggle, [5.0, 5.0], rect(), TouchPhase::Up, 0, &mut sink);
    assert!(sink.is_empty());
    set.touch(toggle, [5.0, 5.0], rect(), TouchPhase::Down, 0, &mut sink);
    set.touch(toggle, [5.0, 5.0], rect(), TouchPhase::Cancel, 0, &mut sink);
    set.touch(toggle, [5.0, 5.0], rect(), TouchPhase::Up, 0, &mut sink);
    assert!(sink.is_empty());
    set.touch(toggle, [5.0, 5.0], rect(), TouchPhase::Down, 0, &mut sink);
    set.touch(toggle, [5.0, 5.0], rect(), TouchPhase::Up, 0, &mut sink);
    assert_eq!(
        sink.get(0),
        Some(WidgetEvent::ToggleChanged {
            widget: toggle,
            on: true
        })
    );
    sink.clear();
    set.touch(toggle, [5.0, 5.0], rect(), TouchPhase::Up, 0, &mut sink);
    assert!(sink.is_empty());
}

#[test]
fn slider_maps_x_to_the_range() {
    let mut set = WidgetSet::new();
    let mut sink = WidgetEventSink::new();
    let slider = set.push(WidgetKind::Slider, 1).unwrap();
    set.slot_mut(slider).unwrap().slider = SliderState {
        value: 0.0,
        min: 0.0,
        max: 10.0,
    };
    set.touch(slider, [50.0, 20.0], rect(), TouchPhase::Move, 0, &mut sink);
    assert_eq!(
        sink.get(0),
        Some(WidgetEvent::SliderChanged {
            widget: slider,
            value: 5.0
        })
    );
}

#[test]
fn scroll_clamps_and_shows_inertia() {
    let mut set = WidgetSet::new();
    let mut sink = WidgetEventSink::new();
    let scroll = set.push(WidgetKind::ScrollContainer, 1).unwrap();
    set.slot_mut(scroll).unwrap().scroll.max_offset = 100.0;
    set.touch(
        scroll,
        [10.0, 100.0],
        rect(),
        TouchPhase::Down,
        0,
        &mut sink,
    );
    set.touch(scroll, [10.0, 60.0], rect(), TouchPhase::Move, 0, &mut sink);
    assert_eq!(set.scroll_offset(scroll), 40.0);
    set.touch(scroll, [10.0, 60.0], rect(), TouchPhase::Up, 0, &mut sink);
    let before = set.scroll_offset(scroll);
    set.step_scroll(1.0 / 60.0);
    assert!(set.scroll_offset(scroll) > before + 1.0);
    assert!(set.scroll_offset(scroll) <= 100.0);
}

#[test]
fn slider_track_tap_emits_on_down() {
    let mut set = WidgetSet::new();
    let mut sink = WidgetEventSink::new();
    let slider = set.push(WidgetKind::Slider, 1).unwrap();
    set.touch(slider, [75.0, 20.0], rect(), TouchPhase::Down, 0, &mut sink);
    assert_eq!(
        sink.as_slice(),
        &[WidgetEvent::SliderChanged {
            widget: slider,
            value: 0.75
        }]
    );
}

#[test]
fn unvalidated_negative_scroll_range_never_panics() {
    let mut set = WidgetSet::new();
    let mut sink = WidgetEventSink::new();
    let scroll = set.push(WidgetKind::ScrollContainer, 1).unwrap();
    set.slot_mut(scroll).unwrap().scroll.max_offset = -10.0;
    set.touch(
        scroll,
        [10.0, 100.0],
        rect(),
        TouchPhase::Down,
        0,
        &mut sink,
    );
    set.touch(scroll, [10.0, 60.0], rect(), TouchPhase::Move, 0, &mut sink);
    set.touch(scroll, [10.0, 60.0], rect(), TouchPhase::Up, 0, &mut sink);
    set.step_scroll(1.0 / 60.0);
    assert_eq!(set.scroll_offset(scroll), 0.0);
}

#[test]
fn inertia_damping_is_independent_of_frame_rate() {
    let mut set = WidgetSet::new();
    let scroll = set.push(WidgetKind::ScrollContainer, 1).unwrap();
    set.slot_mut(scroll).unwrap().scroll.max_offset = 1000.0;
    let mut sink = WidgetEventSink::new();
    set.touch(
        scroll,
        [10., 20.],
        rect(),
        TouchPhase::Down,
        1_000,
        &mut sink,
    );
    set.touch(
        scroll,
        [10., 8.],
        rect(),
        TouchPhase::Move,
        21_000,
        &mut sink,
    );
    set.touch(scroll, [10., 8.], rect(), TouchPhase::Up, 21_000, &mut sink);
    let initial_offset = set.scroll_offset(scroll);
    let mut twice = set.clone();
    let mut four = set.clone();
    set.step_scroll(1.0 / 30.0);
    twice.step_scroll(1.0 / 60.0);
    twice.step_scroll(1.0 / 60.0);
    assert!(
        (set.slot(scroll).unwrap().scroll.velocity - twice.slot(scroll).unwrap().scroll.velocity)
            .abs()
            < 1e-5
    );
    four.step_scroll(0.);
    assert_eq!(four.scroll_offset(scroll), initial_offset);
    for _ in 0..4 {
        four.step_scroll(1. / 120.);
    }
    for state in [&set, &twice, &four] {
        assert!((state.scroll_offset(scroll) - initial_offset - 19.2).abs() < 1e-5);
        assert!((state.slot(scroll).unwrap().scroll.velocity - 8.464).abs() < 1e-5);
    }
}

#[test]
fn modal_dismissal_reports_the_widget() {
    let mut set = WidgetSet::new();
    let mut sink = WidgetEventSink::new();
    let modal = set.push(WidgetKind::Modal, 1).unwrap();
    assert_eq!(set.modal(), Some(modal));
    assert!(set.dismiss_modal(&mut sink));
    assert_eq!(set.modal(), None);
    assert!(!set.dismiss_modal(&mut sink));
}
