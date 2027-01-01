//! Name-addressed runtime UI mutation tests.

use mp_platform::SafeAreaInsets;
use mp_runtime::ui::{
    MAX_LABEL_BYTES, UiMutations, UiTree, UiValue, WidgetEvent, WidgetEventSink, ui_tree_for,
};
use mp_runtime::{GameApp, TouchEvent, TouchPhase};
use mp_schema::UiDoc;

const ROOT: &str = r#"{"root":{"type":"stack","name":"panel","width":400,"height":400,"children":[
    {"type":"button","name":"play","label":"Play","width":200,"height":60},
    {"type":"toggle","name":"sound","label":"Sound","on":false,"width":200,"height":60},
    {"type":"slider","name":"volume","value":0.5,"min":0,"max":1,"width":200,"height":60},
    {"type":"scroll","name":"list","width":200,"height":100,"max_offset":200,"children":[
        {"type":"button","name":"row","label":"Row","width":180,"height":60}
    ]},
    {"type":"text","name":"title","text":"Hello","width":200,"height":40},
    {"type":"modal","name":"confirm","open":false,"children":[
        {"type":"button","name":"confirm_ok","label":"OK","width":100,"height":40}
    ]}
]}}"#;

fn tree() -> UiTree {
    let doc: UiDoc = serde_json::from_str(ROOT).expect("fixture parses");
    let mut tree = UiTree::from_doc(&doc);
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    tree
}

fn touch(x: f32, y: f32, phase: TouchPhase, timestamp_us: u64) -> TouchEvent {
    TouchEvent {
        pointer_id: 0,
        x,
        y,
        phase,
        timestamp_us,
    }
}

fn tap(tree: &mut UiTree, sink: &mut WidgetEventSink, x: f32, y: f32) {
    tree.apply_touch(touch(x, y, TouchPhase::Down, 0), sink);
    tree.apply_touch(touch(x, y, TouchPhase::Up, 1_000), sink);
}

#[test]
fn names_resolve_widgets_and_nodes_without_changing_positional_lookup() {
    let tree = tree();
    assert_eq!(tree.node_by_name("panel"), Some(0));
    assert_eq!(tree.node_by_name("play"), Some(1));
    assert_eq!(tree.node_by_name("title"), Some(6));
    assert_eq!(tree.node_by_name("confirm_ok"), Some(8));
    assert_eq!(tree.widget_by_name("play"), Some(0));
    assert_eq!(tree.widget_by_name("sound"), Some(1));
    assert_eq!(tree.widget_by_name("volume"), Some(2));
    assert_eq!(tree.widget_by_name("list"), Some(3));
    assert_eq!(tree.widget_by_name("row"), Some(4));
    assert_eq!(tree.widget_by_name("confirm"), Some(5));
    assert_eq!(tree.widget_by_name("confirm_ok"), Some(6));
    assert_eq!(tree.widget_by_name("title"), None);
    assert_eq!(tree.widgets().slot(0).unwrap().node, 1);
    assert_eq!(tree.widgets().slot(0).unwrap().label.as_str(), "Play");
    assert_eq!(tree.widgets().widget_for_node(1), Some(0));
    assert_eq!(tree.widgets().widget_for_node(5), Some(4));
    assert_eq!(tree.widget_by_name("missing"), None);
}

#[test]
fn set_label_updates_a_named_button_and_truncates_at_label_capacity() {
    let mut tree = tree();
    assert!(tree.set_label("play", "Go"));
    assert_eq!(tree.widgets().slot(0).unwrap().label.as_str(), "Go");
    assert_eq!(tree.widgets().truncated_labels(), 0);
    let long = "x".repeat(MAX_LABEL_BYTES + 20);
    assert!(tree.set_label("play", &long));
    assert_eq!(
        tree.widgets().slot(0).unwrap().label.as_str().len(),
        MAX_LABEL_BYTES
    );
    assert_eq!(tree.widgets().truncated_labels(), 1);
    assert!(tree.set_label("sound", "Mute"));
    assert_eq!(tree.widgets().slot(1).unwrap().label.as_str(), "Mute");
}

#[test]
fn set_toggle_and_slider_mutate_values_and_clamp() {
    let mut tree = tree();
    assert!(tree.set_toggle("sound", true));
    assert!(tree.widgets().slot(1).unwrap().toggle.on);
    assert!(tree.set_slider("volume", 2.0));
    assert_eq!(tree.widgets().slot(2).unwrap().slider.value, 1.0);
    assert!(tree.set_slider("volume", -3.0));
    assert_eq!(tree.widgets().slot(2).unwrap().slider.value, 0.0);
    assert!(tree.set_slider("volume", 0.25));
    assert_eq!(tree.widgets().slot(2).unwrap().slider.value, 0.25);
    assert!(!tree.set_slider("volume", f32::NAN));
    assert!(!tree.set_slider("volume", f32::INFINITY));
    assert_eq!(tree.widgets().slot(2).unwrap().slider.value, 0.25);
}

#[test]
fn set_scroll_offset_clamps_and_rebuilds_hit_targets() {
    let mut tree = tree();
    assert!(tree.set_scroll_offset("list", 999.0));
    assert_eq!(tree.widgets().slot(3).unwrap().scroll.offset, 200.0);
    assert!(tree.set_scroll_offset("list", -5.0));
    assert_eq!(tree.widgets().slot(3).unwrap().scroll.offset, 0.0);
    let raw = tree.rect(5).expect("row rect");
    assert_eq!(raw.y, 180.0);
    assert!(tree.set_scroll_offset("list", 40.0));
    assert_eq!(tree.widgets().slot(3).unwrap().scroll.offset, 40.0);
    let point = [raw.x + 10.0, 190.0];
    let target = tree.hit_map().hit_target(point).expect("row hit");
    assert_eq!(target.widget, 4);
    assert_eq!(target.rect.y, 140.0);
    assert!(tree.set_scroll_offset("list", 0.0));
    let restored = tree.hit_map().hit_target(point).expect("row hit at rest");
    assert_eq!(restored.rect.y, 180.0);
}

#[test]
fn set_modal_open_toggles_the_modal_stack_and_backdrop() {
    let mut tree = tree();
    assert!(!tree.has_open_modal());
    assert_eq!(tree.hit_map().hit([10.0, 30.0]), Some(0));
    assert!(tree.set_modal_open("confirm", true));
    assert!(tree.has_open_modal());
    assert_eq!(tree.hit_map().hit([10.0, 30.0]), None);
    let mut sink = WidgetEventSink::new();
    tap(&mut tree, &mut sink, 10.0, 30.0);
    assert!(sink.is_empty(), "backdrop must not click the scene behind");
    let ok = tree.rect(8).expect("confirm button rect");
    tap(&mut tree, &mut sink, ok.x + 5.0, ok.y + 5.0);
    assert_eq!(sink.as_slice(), &[WidgetEvent::Click { widget: 6 }]);
    assert!(tree.set_modal_open("confirm", false));
    assert!(!tree.has_open_modal());
    assert_eq!(tree.hit_map().hit([10.0, 30.0]), Some(0));
}

#[test]
fn set_disabled_blocks_clicks_across_a_named_subtree() {
    let mut tree = tree();
    assert!(tree.set_disabled("list", true));
    let row = tree.rect(5).unwrap();
    let mut sink = WidgetEventSink::new();
    tap(&mut tree, &mut sink, row.x + 10.0, row.y + 10.0);
    assert!(sink.is_empty(), "disabled row must not click");
    let scroll = tree.rect(4).unwrap();
    tree.apply_touch(
        touch(scroll.x + 50.0, scroll.y + 80.0, TouchPhase::Down, 0),
        &mut sink,
    );
    tree.apply_touch(
        touch(scroll.x + 50.0, scroll.y + 20.0, TouchPhase::Move, 16_000),
        &mut sink,
    );
    assert_eq!(
        tree.widgets().slot(3).unwrap().scroll.offset,
        0.0,
        "disabled scroll must not drag"
    );
    tap(&mut tree, &mut sink, 10.0, 30.0);
    assert_eq!(
        sink.as_slice(),
        &[WidgetEvent::Click { widget: 0 }],
        "siblings outside the disabled subtree still click"
    );
    sink.clear();
    assert!(tree.set_disabled("list", false));
    tap(&mut tree, &mut sink, row.x + 10.0, row.y + 10.0);
    assert_eq!(sink.as_slice(), &[WidgetEvent::Click { widget: 4 }]);
}

#[test]
fn set_visible_hides_subtree_from_hits_and_reflows_after_update() {
    let mut tree = tree();
    assert_eq!(tree.hit_map().hit([10.0, 30.0]), Some(0));
    assert!(tree.set_visible("play", false));
    assert!(tree.node_hidden(1));
    assert_eq!(tree.hit_map().hit([10.0, 30.0]), None);
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.rect(2).unwrap().y, 0.0);
    assert_eq!(tree.hit_map().hit([10.0, 30.0]), Some(1));
    assert!(tree.set_visible("play", true));
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    assert_eq!(tree.rect(2).unwrap().y, 60.0);
    assert_eq!(tree.hit_map().hit([10.0, 30.0]), Some(0));
    let row = tree.rect(5).unwrap();
    assert!(tree.set_visible("list", false));
    assert!(tree.node_hidden(5));
    assert_eq!(tree.hit_map().hit([row.x + 10.0, row.y + 10.0]), None);
    assert!(tree.set_visible("list", true));
    assert_eq!(tree.hit_map().hit([row.x + 10.0, row.y + 10.0]), Some(4));
    assert!(
        tree.set_visible("play", true),
        "no-op visibility returns true"
    );
}

#[test]
fn unknown_names_and_wrong_kinds_return_false() {
    let mut tree = tree();
    assert_eq!(tree.widget_by_name("nope"), None);
    assert_eq!(tree.node_by_name("nope"), None);
    assert!(!tree.set_label("nope", "x"));
    assert!(!tree.set_label("volume", "x"));
    assert!(!tree.set_label("title", "x"));
    assert!(!tree.set_toggle("play", true));
    assert!(!tree.set_toggle("nope", true));
    assert!(!tree.set_slider("sound", 0.5));
    assert!(!tree.set_slider("volume", f32::NAN));
    assert!(!tree.set_scroll_offset("play", 10.0));
    assert!(!tree.set_scroll_offset("list", f32::INFINITY));
    assert!(!tree.set_modal_open("play", true));
    assert!(!tree.set_visible("nope", false));
    assert!(!tree.set_disabled("nope", true));
    assert!(
        !tree.set_disabled("title", true),
        "text subtree has no interactive widgets"
    );
    assert_eq!(tree.widgets().slot(2).unwrap().label.as_str(), "");
    assert_eq!(tree.widgets().slot(2).unwrap().slider.value, 0.5);
}

#[test]
fn ui_mutations_keep_last_value_per_name_and_kind() {
    let mut mutations = UiMutations::new();
    assert!(mutations.is_empty());
    assert_eq!(mutations.len(), 0);
    assert!(mutations.set_label("play", "A"));
    assert!(mutations.set_label("play", "B"));
    assert!(mutations.set_toggle("sound", true));
    assert!(mutations.set_slider("volume", 0.2));
    assert!(mutations.set_slider("volume", 0.7));
    assert!(mutations.set_visible("panel", false));
    assert!(mutations.set_disabled("panel", true));
    assert!(mutations.set_visible("panel", true));
    assert_eq!(mutations.len(), 5);
    match mutations.entries() {
        [label, toggle, slider, visible, disabled] => {
            assert_eq!(label.name.as_str(), "play");
            assert!(matches!(label.value, UiValue::Label(text) if text.as_str() == "B"));
            assert_eq!(toggle.value, UiValue::Toggle(true));
            assert_eq!(slider.value, UiValue::Slider(0.7));
            assert_eq!(visible.value, UiValue::Visible(true));
            assert_eq!(disabled.value, UiValue::Disabled(true));
        }
        other => panic!("unexpected entries: {other:?}"),
    }
    assert!(!mutations.set_label("", "x"));
    assert!(!mutations.set_label("too_long_for_a_widget_name_0123456789", "x"));
    for index in 0..251 {
        let name = format!("n{index}");
        assert!(mutations.set_toggle(&name, true));
    }
    assert_eq!(mutations.len(), 256);
    assert!(mutations.set_visible("panel", false));
    assert_eq!(mutations.dropped(), 0);
    assert!(!mutations.set_label("extra", "x"));
    assert_eq!(mutations.dropped(), 1);
    mutations.clear();
    assert!(mutations.is_empty());
    assert_eq!(mutations.dropped(), 0);
}

#[test]
fn game_app_mutations_apply_when_the_tree_is_built() {
    let scene: mp_schema::Scene = serde_json::from_str(
        r#"{"version":1,"name":"mut","canvas":{"width":400,"height":400},"ui":{"root":
        {"type":"stack","name":"panel","width":400,"height":400,"children":[
            {"type":"button","name":"play","label":"Play","width":200,"height":60}
        ]}}}"#,
    )
    .expect("scene parses");
    let mut app = GameApp::from_scene(scene, 1).expect("app builds");
    assert!(app.ui_mutations().is_empty());
    assert!(app.ui_set_label("play", "Go"));
    assert_eq!(app.ui_mutations().len(), 1);
    let tree = ui_tree_for(&app).expect("tree builds");
    assert_eq!(tree.widget_by_name("play"), Some(0));
    assert_eq!(tree.widgets().slot(0).unwrap().label.as_str(), "Go");
    assert!(app.ui_set_visible("panel", false));
    let hidden = ui_tree_for(&app).expect("tree rebuilds");
    assert!(hidden.node_hidden(0));
}

fn mutation_app() -> GameApp {
    let scene = serde_json::from_value(serde_json::json!({
        "version": 1, "name": "mutations", "canvas": {"width": 400, "height": 400},
        "ui": serde_json::from_str::<serde_json::Value>(ROOT).unwrap()
    }))
    .unwrap();
    GameApp::from_scene(scene, 1).unwrap()
}

#[test]
fn oversized_runtime_labels_preserve_queued_value_and_count_utf8_bytes_once() {
    let mut app = mutation_app();
    let mut tree = None;
    for (accepted, rejected) in [
        ("a".repeat(96), "b".repeat(97)),
        ("é".repeat(48), "é".repeat(49)),
    ] {
        let before = app.dropped_labels();
        let misses = app.missed_name_lookups();
        assert!(app.ui_set_label("play", &accepted));
        assert!(!app.ui_set_label("play", &rejected));
        assert_eq!(app.dropped_labels(), before + 1);
        assert_eq!(app.ui_get_text("play"), Some(accepted.as_str()));
        assert_eq!(app.ui_mutations().len(), 1);
        assert_eq!(app.ui_mutations().dropped(), 0);
        assert_eq!(app.missed_name_lookups(), misses);
        app.present_headless_ui(&mut tree);
        let tree = tree.as_ref().unwrap();
        let widget = tree.widget_by_name("play").unwrap();
        assert_eq!(
            tree.widgets().slot(widget).unwrap().label.as_str(),
            accepted
        );
        assert_eq!(app.dropped_labels(), before + 1);
        assert!(app.ui_mutations().is_empty());
    }
    assert_eq!(app.dropped_labels(), 2);
    app.reset_dropped_labels();
    assert_eq!(app.dropped_labels(), 0);
    assert!(!app.ui_set_label("missing", &"x".repeat(97)));
    assert_eq!(app.dropped_labels(), 1);
    let mut invalid = app.scene().clone();
    invalid.root_entities = serde_json::from_value(serde_json::json!([
        {"id":1,"components":{}}, {"id":1,"components":{}}
    ]))
    .unwrap();
    assert!(app.reload_scene(invalid).is_err());
    assert_eq!(app.dropped_labels(), 1);
    app.reload_scene(app.scene().clone()).unwrap();
    assert_eq!(app.dropped_labels(), 0);
}

#[test]
fn visibility_queries_commit_only_at_presentation_and_preserve_child_hides() {
    let mut app = mutation_app();
    let misses = app.missed_name_lookups();
    for name in ["panel", "play", "title", "list", "row"] {
        assert!(app.ui_is_visible(name), "{name}");
    }
    for name in ["", "missing", "confirm", "confirm_ok"] {
        assert!(!app.ui_is_visible(name), "{name}");
    }
    assert!(app.ui_set_visible("title", false));
    assert!(app.ui_is_visible("title"));
    let _snapshot = ui_tree_for(&app).unwrap();
    assert!(app.ui_is_visible("title"));
    let mut tree = None;
    app.sync_ui(&mut tree);
    assert!(app.ui_is_visible("title"));
    app.present_headless_ui(&mut tree);
    assert!(!app.ui_is_visible("title"));
    assert!(app.ui_set_visible("panel", false));
    assert!(app.ui_is_visible("panel"));
    assert!(app.ui_is_visible("play"));
    app.present_headless_ui(&mut tree);
    assert!(!app.ui_is_visible("panel"));
    assert!(!app.ui_is_visible("play"));
    assert!(app.ui_set_visible("panel", true));
    assert!(!app.ui_is_visible("panel"));
    app.present_headless_ui(&mut tree);
    assert!(app.ui_is_visible("panel"));
    assert!(app.ui_is_visible("play"));
    assert!(!app.ui_is_visible("title"));
    assert!(app.ui_set_visible("title", true));
    assert!(!app.ui_is_visible("title"));
    assert!(app.ui_set_disabled("play", true));
    assert!(app.ui_set_modal_open("confirm", true));
    assert!(!app.ui_is_visible("confirm_ok"));
    app.present_headless_ui(&mut tree);
    for name in ["title", "play", "confirm", "confirm_ok"] {
        assert!(app.ui_is_visible(name), "{name}");
    }
    assert!(app.ui_set_modal_open("confirm", false));
    assert!(app.ui_is_visible("confirm_ok"));
    app.present_headless_ui(&mut tree);
    assert!(!app.ui_is_visible("confirm"));
    assert!(!app.ui_is_visible("confirm_ok"));
    assert!(app.ui_set_visible("missing", true));
    assert!(!app.ui_is_visible("missing"));
    assert_eq!(app.missed_name_lookups(), misses);
    let badge = app.ui_create_badge("live", "LIVE").unwrap();
    assert!(app.ui_is_visible("live"));
    assert!(app.ui_set_visible("live", false));
    assert!(app.ui_is_visible("live"));
    app.present_headless_ui(&mut tree);
    assert!(!app.ui_is_visible("live"));
    assert!(app.ui_remove(badge));
    assert!(!app.ui_is_visible("live"));
    assert!(app.ui_set_visible("panel", false));
    app.present_headless_ui(&mut tree);
    app.reload_scene(app.scene().clone()).unwrap();
    assert!(app.ui_is_visible("panel"));
    assert!(app.ui_is_visible("title"));
    assert!(!app.ui_is_visible("live"));
}
