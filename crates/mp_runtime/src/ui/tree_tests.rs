use super::*;
use crate::{TouchPhase, WidgetEvent};
use mp_ui::UIStyle;

fn doc(json: &str) -> UiDoc {
    serde_json::from_str(json).unwrap()
}

fn touch(x: f32, y: f32, phase: TouchPhase) -> TouchEvent {
    TouchEvent {
        pointer_id: 0,
        x,
        y,
        phase,
        timestamp_us: 0,
    }
}

#[test]
fn update_fills_the_cached_layout() {
    let mut tree = UiTree::new(UINode::with_children(
        UIStyle::row().with_padding([10.0, 20.0, 10.0, 20.0]),
        vec![UINode::leaf(30.0, 30.0)],
    ));
    tree.update([200.0, 100.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.layout().len(), 2);
    assert_eq!(tree.rect(1).map(|rect| rect.x), Some(10.0));
}

#[test]
fn set_root_changes_the_result() {
    let mut tree = UiTree::empty();
    tree.set_root(UINode::leaf(20.0, 20.0));
    tree.update([50.0, 50.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.layout().len(), 1);
    tree.set_root(UINode::with_children(
        UIStyle::column(),
        vec![UINode::leaf(10.0, 10.0)],
    ));
    tree.update([50.0, 50.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.layout().len(), 2);
}

#[test]
fn a_button_tap_emits_one_click() {
    let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","width":200,"height":200,
                "children":[{"type":"button","label":"Play","width":100,"height":100}]}}"#));
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.widgets().len(), 1);
    let mut sink = WidgetEventSink::new();
    assert!(tree.apply_touch(touch(50.0, 50.0, TouchPhase::Down), &mut sink));
    assert!(tree.apply_touch(touch(50.0, 50.0, TouchPhase::Up), &mut sink));
    assert!(matches!(sink.get(0), Some(WidgetEvent::Click { .. })));
}

#[test]
fn taps_outside_widgets_are_not_consumed() {
    let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","width":200,"height":200,
                "children":[{"type":"button","label":"Play","width":100,"height":100}]}}"#));
    tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
    let mut sink = WidgetEventSink::new();
    assert!(!tree.apply_touch(touch(150.0, 150.0, TouchPhase::Down), &mut sink));
}

#[test]
fn modal_backdrop_blocks_the_button_behind_it() {
    let mut tree = UiTree::from_doc(&doc(
        r#"{"root":{"type":"stack","width":400,"height":400,"children":[
                {"type":"button","label":"Behind","width":200,"height":100},
                {"type":"modal","open":true,"children":[
                    {"type":"button","label":"Inside","width":100,"height":50}
                ]}
            ]}}"#,
    ));
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert!(tree.has_open_modal());
    // Layer-0 targets are pruned while the modal is open, so the backdrop can
    // never resolve to the button behind it.
    assert_eq!(tree.hit_map().hit([10.0, 10.0]), None);
    let mut sink = WidgetEventSink::new();
    assert!(tree.apply_touch(touch(10.0, 10.0, TouchPhase::Down), &mut sink));
    assert!(tree.apply_touch(touch(10.0, 10.0, TouchPhase::Up), &mut sink));
    assert!(
        sink.is_empty(),
        "backdrop tap must not click the scene button"
    );
    // Inside the panel the modal's own child stays reachable and outranks the
    // container that was pushed before it.
    let inside = tree.widgets().widget_for_node(3).unwrap();
    assert!(tree.apply_touch(touch(50.0, 125.0, TouchPhase::Down), &mut sink));
    assert!(tree.apply_touch(touch(50.0, 125.0, TouchPhase::Up), &mut sink));
    assert_eq!(sink.len(), 1);
    assert!(matches!(
        sink.get(0),
        Some(WidgetEvent::Click { widget }) if widget == inside
    ));
}

#[test]
fn modal_blocks_the_scene_and_back_closes_it() {
    let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","children":[
                {"type":"button","label":"Play","width":200,"height":100},
                {"type":"modal","open":true,"children":[
                    {"type":"button","label":"Close","width":400,"height":400}
                ]}
            ]}}"#));
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert!(tree.has_open_modal());
    let mut sink = WidgetEventSink::new();
    assert!(tree.apply_touch(touch(10.0, 10.0, TouchPhase::Down), &mut sink));
    assert!(sink.is_empty());
    assert!(tree.handle_back(&mut sink));
    assert!(!tree.has_open_modal());
    assert!(matches!(
        sink.get(0),
        Some(WidgetEvent::ModalDismissed { .. })
    ));
    assert!(!tree.handle_back(&mut sink));
}
