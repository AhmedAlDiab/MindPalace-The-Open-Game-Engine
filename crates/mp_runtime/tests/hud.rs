//! End-to-end HUD queue, badge ownership and interaction contracts.

use mp_platform::SafeAreaInsets;
use mp_render_2d::QuadBatch;
use mp_runtime::ui::{
    UiPass, UiTheme, UiTree, WidgetEvent, WidgetSlot, emit_top, emit_ui_pass, prepare_ui,
    ui_diagnostics_for, ui_tree_for,
};
use mp_runtime::{GameApp, TouchEvent, TouchPhase};
use serde_json::{Value, json};

#[path = "hud/scenes.rs"]
mod scenes;

fn screen(children: Value) -> GameApp {
    let scene = serde_json::from_value(json!({
        "name":"hud", "canvas":{"width":200,"height":400},
        "ui":{"root":{"type":"stack","children":children}}
    }))
    .unwrap();
    GameApp::from_scene(scene, 1).unwrap()
}

fn slot<'a>(tree: &'a UiTree, name: &str) -> &'a WidgetSlot {
    let id = tree.widget_by_name(name).unwrap();
    tree.widgets().slot(id).unwrap()
}

fn touch(phase: TouchPhase) -> TouchEvent {
    TouchEvent {
        pointer_id: 3,
        x: 100.0,
        y: 12.0,
        phase,
        timestamp_us: 1,
    }
}

#[test]
fn named_writes_resolve_by_kind_and_preserve_authored_disabled() {
    let mut app = screen(json!([
        {"type":"button","name":"lock","label":"Lock","disabled":true,"height":40},
        {"type":"text","name":"title","text":"","size":18},
        {"type":"toggle","name":"sound","label":"Sound"},
        {"type":"slider","name":"gain","detents":3},
        {"type":"progress_bar","name":"hp","max":10},
        {"type":"gauge","name":"xp"},
        {"type":"radial_dial","name":"dial","detents":5},
        {"type":"badge","name":"tag","label":"old"},
        {"type":"image","name":"icon","sprite":"star"}
    ]));
    let mut ui = None;
    app.present_headless_ui(&mut ui);
    let check_disabled = |tree: &UiTree, disabled| {
        let theme = UiTheme::DARK;
        let diag = ui_diagnostics_for(tree, &theme, None, [200., 400.]);
        assert_eq!(diag.widgets[0].disabled, disabled);
        let mut batch = QuadBatch::with_capacity(32);
        emit_ui_pass(
            tree,
            &theme,
            None,
            [200., 400.],
            SafeAreaInsets::ZERO,
            UiPass::Base,
            &mut batch,
        );
        let fill = if disabled {
            theme.surface_disabled
        } else {
            theme.surface
        };
        assert_eq!(batch.instances()[0].color_rgba, theme.lin(fill));
    };
    let tree = ui.as_mut().unwrap();
    assert!(slot(tree, "lock").button.disabled);
    check_disabled(tree, true);
    for phase in [TouchPhase::Down, TouchPhase::Up] {
        assert!(tree.apply_touch(touch(phase), app.ui_events_mut()));
    }
    assert!(!slot(tree, "lock").button.pressed);
    assert!(app.ui_events().is_empty());
    for name in ["lock", "title", "sound", "tag"] {
        assert!(app.ui_set_label(name, "new"));
    }
    assert!(app.ui_set_disabled("lock", false));
    assert!(app.ui_set_toggle("sound", true));
    for (name, value) in [("gain", 0.6), ("hp", 14.), ("xp", -1.), ("dial", 0.3)] {
        assert!(app.ui_set_slider(name, value));
    }
    let tint = [0.5, 0., 1., 0.25];
    assert!(app.ui_set_color("icon", tint));
    assert!(!app.ui_set_color("icon", [f32::NAN; 4]));
    assert!(!app.ui_set_slider("hp", f32::INFINITY));
    // Valid writes are accepted even when their target cannot apply them.
    assert!(app.ui_set_color("tag", tint));
    assert!(app.ui_set_label("icon", "ignored"));
    assert!(app.ui_set_toggle("missing", true));
    assert_eq!(app.ui_mutations().len(), 14);
    assert_eq!(app.present_ui(&mut ui), 11);
    assert!(app.ui_mutations().is_empty());
    let tree = ui.as_mut().unwrap();
    let title = tree.node_by_name("title").unwrap();
    assert!(tree.widget_by_name("title").is_none());
    assert!(!tree.set_label("title", "wrong table"));
    assert_eq!(tree.widgets().text_for_node(title), Some("new"));
    assert_eq!(tree.widgets().text_size(title), Some(18.));
    for name in ["lock", "sound", "tag"] {
        assert_eq!(slot(tree, name).label.as_str(), "new");
    }
    assert!(slot(tree, "sound").toggle.on);
    assert_eq!(slot(tree, "icon").image.tint, tint);
    assert!(!tree.set_color("lock", tint));
    for (name, expected) in [("gain", 0.5), ("hp", 10.), ("xp", 0.), ("dial", 0.25)] {
        assert_eq!(slot(tree, name).slider.value, expected);
    }
    tree.update([200., 400.], SafeAreaInsets::ZERO);
    assert!(slot(tree, "lock").button.disabled);
    check_disabled(tree, false);
    for phase in [TouchPhase::Down, TouchPhase::Up] {
        assert!(tree.apply_touch(touch(phase), app.ui_events_mut()));
    }
    assert!(!slot(tree, "lock").button.pressed);
    assert_eq!(app.ui_events(), &[WidgetEvent::Click { widget: 0 }]);
    app.ui_events_mut().clear();
    assert!(app.ui_set_disabled("lock", true));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    check_disabled(tree, true);
    for phase in [TouchPhase::Down, TouchPhase::Up] {
        assert!(tree.apply_touch(touch(phase), app.ui_events_mut()));
    }
    assert!(!slot(tree, "lock").button.pressed);
    assert!(app.ui_events().is_empty());
}

#[test]
fn full_queue_coalesces_by_kind_and_keeps_complete_utf8() {
    let mut app = screen(json!([]));
    let name = "é".repeat(16);
    let label = "界".repeat(32);
    assert!(app.ui_create_badge(&name, &label).is_some());
    assert_eq!(app.ui_create_badge("over", &format!("{label}x")), None);
    assert_eq!(app.ui_create_badge(&format!("{name}x"), ""), None);
    assert!(!app.ui_set_label(&format!("{name}x"), "bad"));
    let mut tree = None;
    app.present_ui(&mut tree);
    assert_eq!(slot(tree.as_ref().unwrap(), &name).label.as_str(), label);
    assert!(app.ui_set_label(&name, "first"));
    assert!(app.ui_set_visible(&name, true));
    for i in 0..254 {
        assert!(app.ui_set_color(&format!("image{i}"), [1.; 4]));
    }
    assert_eq!(app.ui_mutations().len(), 256);
    assert!(app.ui_set_color("image253", [0.; 4]));
    let prefix = "x".repeat(95);
    assert!(!app.ui_set_label(&name, &format!("{prefix}é")));
    assert!(app.ui_set_label(&name, &prefix));
    assert!(app.ui_set_visible(&name, false));
    assert!(!app.ui_set_disabled(&name, true));
    assert_eq!(app.ui_mutations().dropped(), 1);
    assert_eq!(app.present_ui(&mut tree), 2);
    let tree = tree.as_ref().unwrap();
    let badge = slot(tree, &name);
    assert_eq!(badge.label.as_str(), prefix);
    assert!(tree.node_hidden(badge.node));
    assert!(!badge.disabled);
}

#[test]
fn badge_capacity_respects_independent_widget_name_and_text_tables() {
    for (children, available, widgets, texts) in [
        (vec![json!({"type":"badge"}); 255], 1, 256, 0),
        (
            (0..255)
                .map(|i| json!({"type":"stack","name":format!("n{i}")}))
                .collect(),
            1,
            1,
            0,
        ),
        (vec![json!({"type":"text","text":"ok"}); 128], 256, 256, 128),
    ] {
        let mut app = screen(Value::Array(children));
        let mut handle = 0;
        for i in 0..available {
            handle = app.ui_create_badge(&format!("b{i}"), "ok").unwrap();
        }
        assert!(app.ui_set_visible("overflow", false));
        assert_eq!(app.ui_create_badge("overflow", "bad"), None);
        assert_eq!(app.ui_mutations().len(), 1);
        let mut ui = None;
        assert_eq!(app.present_ui(&mut ui), 0);
        let tree = ui.as_ref().unwrap();
        assert!(tree.node_by_name("overflow").is_none());
        assert_eq!(tree.widgets().len(), widgets);
        assert_eq!(tree.widgets().texts().len(), texts);
        assert_eq!(tree.widgets().dropped_names(), 0);
        assert_eq!(tree.widgets().dropped_widgets(), 0);
        assert!(app.ui_remove(handle));
        let replacement = app.ui_create_badge("overflow", "ok").unwrap();
        assert_ne!(replacement, handle);
        assert!(!app.ui_remove(handle));
        app.present_ui(&mut ui);
        assert_eq!(slot(ui.as_ref().unwrap(), "overflow").label.as_str(), "ok");
    }
}

#[test]
fn suffix_compaction_preserves_capture_survivors_and_authored_ids() {
    let mut app = screen(json!([
        {"type":"button","name":"play","label":"Play","height":50},
        {"type":"text","name":"score","text":"0"},
        {"type":"grid_layout","name":"grid","children":[{"type":"badge","name":"cell"}]}
    ]));
    let hash = app.snapshot().state_hash;
    for reserved in ["", "score", "play", "grid", "cell"] {
        assert_eq!(app.ui_create_badge(reserved, "bad"), None);
    }
    let first = app.ui_create_badge("first", "1").unwrap();
    let keep = app.ui_create_badge("keep", "2").unwrap();
    assert!(first > u64::from(u16::MAX) && keep <= GameApp::MAX_EXACT_SCRIPT_ID);
    assert!(app.ui_set_label("play", "Go"));
    assert!(app.ui_set_label("keep", "saved"));
    assert!(app.ui_set_visible("keep", false));
    assert!(app.ui_set_disabled("keep", true));
    let mut ui = None;
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    let cell = slot(tree, "cell").node;
    assert_eq!(slot(tree, "first").node, cell + 1);
    assert_eq!(tree.hit_map().hit([100., 12.]), Some(0));
    assert!(tree.apply_touch(touch(TouchPhase::Down), app.ui_events_mut()));
    assert!(tree.set_pin_point("keep", [100., 200.]));
    assert!(app.ui_set_label("first", "stale"));
    assert!(app.ui_set_visible("first", false));
    assert!(app.ui_set_label("score", "9"));
    assert_eq!(app.ui_create_badge("first", "bad"), None);
    assert!(!app.ui_remove(u64::from(slot(tree, "first").node)));
    assert_eq!(app.ui_mutations().len(), 3);
    assert!(app.ui_remove(first));
    assert_eq!(app.ui_mutations().len(), 1);
    assert!(app.ui_set_visible("first", false));
    let fresh = app.ui_create_badge("first", "fresh").unwrap();
    assert_ne!(first, fresh);
    assert!(!app.ui_remove(first));
    app.present_headless_ui(&mut ui);
    let tree = ui.as_mut().unwrap();
    assert_eq!(slot(tree, "cell").node, cell);
    assert_eq!(tree.widget_by_name("play"), Some(0));
    assert_eq!(slot(tree, "play").label.as_str(), "Go");
    assert_eq!(tree.widgets().text_for_node(2), Some("9"));
    let saved = slot(tree, "keep");
    assert_eq!(saved.label.as_str(), "saved");
    assert!(saved.disabled && tree.node_hidden(saved.node));
    assert!(tree.pins().get(saved.node).is_some());
    let new = slot(tree, "first");
    assert_eq!(new.label.as_str(), "fresh");
    assert!(!tree.node_hidden(new.node));
    assert!(tree.pins().get(new.node).is_none());
    assert!(tree.apply_touch(touch(TouchPhase::Up), app.ui_events_mut()));
    assert_eq!(app.ui_events(), &[WidgetEvent::Click { widget: 0 }]);
    assert!(app.ui_remove(keep));
    app.ui_create_badge("keep", "reset").unwrap();
    app.present_headless_ui(&mut ui);
    let tree = ui.as_ref().unwrap();
    let reset = slot(tree, "keep");
    assert_eq!(reset.label.as_str(), "reset");
    assert!(!reset.disabled && !tree.node_hidden(reset.node));
    assert!(tree.pins().is_empty());
    assert!(app.ui_remove(fresh));
    assert_eq!(app.snapshot().state_hash, hash);
}

#[test]
fn read_only_snapshot_does_not_replay_the_same_queue_over_live_edits() {
    let mut app = screen(json!([{"type":"toggle","name":"sound","label":"Sound"}]));
    app.ui_create_badge("top", "shown").unwrap();
    assert!(app.ui_set_toggle("sound", true));
    let mut tree = ui_tree_for(&app).unwrap();
    assert!(slot(&tree, "sound").toggle.on);
    assert!(tree.set_toggle("sound", false));
    prepare_ui(&mut tree, &app, app.canvas_size());
    assert!(!slot(&tree, "sound").toggle.on);
    assert_eq!(app.ui_mutations().len(), 1);
    let mut batch = QuadBatch::with_capacity(4);
    let draw = |tree: &UiTree, batch: &mut QuadBatch| {
        emit_top(
            tree,
            &UiTheme::DARK,
            None,
            [200., 400.],
            SafeAreaInsets::ZERO,
            batch,
        );
    };
    draw(&tree, &mut batch);
    assert_eq!(batch.len(), 1);
    assert!(app.ui_set_visible("top", false));
    prepare_ui(&mut tree, &app, app.canvas_size());
    batch.clear();
    draw(&tree, &mut batch);
    assert_eq!(batch.len(), 0);
}
