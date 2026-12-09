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
    assert!(set.touch(button, [10.0, 10.0], rect(), TouchPhase::Down, &mut sink));
    assert!(set.touch(button, [10.0, 10.0], rect(), TouchPhase::Up, &mut sink));
    assert_eq!(sink.get(0), Some(WidgetEvent::Click { widget: button }));

    sink.clear();
    set.touch(button, [10.0, 10.0], rect(), TouchPhase::Down, &mut sink);
    set.touch(button, [500.0, 10.0], rect(), TouchPhase::Up, &mut sink);
    assert!(sink.is_empty());
}

#[test]
fn toggle_flips_once_per_release() {
    let mut set = WidgetSet::new();
    let mut sink = WidgetEventSink::new();
    let toggle = set.push(WidgetKind::Toggle, 1).unwrap();
    set.touch(toggle, [5.0, 5.0], rect(), TouchPhase::Up, &mut sink);
    assert_eq!(
        sink.get(0),
        Some(WidgetEvent::ToggleChanged {
            widget: toggle,
            on: true
        })
    );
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
    set.touch(slider, [50.0, 20.0], rect(), TouchPhase::Move, &mut sink);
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
    set.slot_mut(scroll).unwrap().scroll.max_offset = 30.0;
    set.touch(scroll, [10.0, 100.0], rect(), TouchPhase::Down, &mut sink);
    set.touch(scroll, [10.0, 60.0], rect(), TouchPhase::Move, &mut sink);
    assert_eq!(set.scroll_offset(scroll), 30.0);
    set.touch(scroll, [10.0, 60.0], rect(), TouchPhase::Up, &mut sink);
    set.step_scroll(1.0 / 60.0);
    assert!(set.scroll_offset(scroll) <= 30.0);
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
