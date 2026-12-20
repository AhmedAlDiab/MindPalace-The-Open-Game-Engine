//! World-anchored UI pin projection, hit-testing and diagnostics.

use mp_core::StableId;
use mp_platform::SafeAreaInsets;
use mp_render_2d::CameraView;
use mp_runtime::ui::{PinAnchor, UiTheme, UiTree, WidgetEvent, diagnose_ui, ui_tree_for};
use mp_runtime::{GameApp, TouchEvent, TouchPhase};
use mp_schema::{Scene, UiDoc};

fn scene(json: &str) -> Scene {
    serde_json::from_str(json).expect("scene parses")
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

fn close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.01,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn world_pin_projects_entity_camera_and_ignores_shake() {
    let scene = scene(
        r#"{"version":1,"name":"pins","canvas":{"width":400,"height":400},
        "root_entities":[
            {"id":1,"name":"target","components":{"Transform":{"x":300,"y":100}}}
        ],
        "ui":{"root":{"type":"stack","width":400,"height":400,"children":[
            {"type":"button","name":"pin","label":"P","width":80,"height":40},
            {"type":"button","name":"other","label":"O","width":80,"height":40}
        ]}}}"#,
    );
    let mut app = GameApp::from_scene(scene, 3).expect("app builds");
    let mut tree = ui_tree_for(&app).expect("ui tree builds");
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    let target = app.find_named("target").expect("target entity");
    assert!(tree.set_pin_entity("pin", target, [0.0, 0.0]));
    assert!(tree.set_pin_anchor("pin", PinAnchor::Bottom, false));
    tree.update_world_pins(&app);

    let node = tree.node_by_name("pin").expect("pin node");
    let rect = tree.effective_rect(node).expect("effective rect");
    close(rect.x, 260.0);
    close(rect.y, 60.0);
    close(rect.width, 80.0);
    close(rect.height, 40.0);

    let pin_widget = tree.widget_by_name("pin").expect("pin widget");
    for phase in [TouchPhase::Down, TouchPhase::Up] {
        assert!(tree.apply_touch(touch(300.0, 80.0, phase), app.ui_events_mut()));
    }
    assert_eq!(
        app.ui_events(),
        &[WidgetEvent::Click { widget: pin_widget }]
    );
    app.ui_events_mut().clear();
    // The old flow position has no hit target once the pin moved.
    for phase in [TouchPhase::Down, TouchPhase::Up] {
        assert!(!tree.apply_touch(touch(40.0, 20.0, phase), app.ui_events_mut()));
    }
    assert!(app.ui_events().is_empty());

    app.camera_rig_mut().set_position([250.0, 100.0]);
    app.camera_rig_mut().set_zoom(2.0);
    tree.update_world_pins(&app);
    let rect = tree.effective_rect(node).expect("effective rect");
    close(rect.x, 260.0);
    close(rect.y, 160.0);

    // Presentation-only shake must not move a world-anchored pin.
    app.camera_rig_mut().add_trauma(1.0);
    app.step();
    tree.update_world_pins(&app);
    let rect = tree.effective_rect(node).expect("effective rect");
    close(rect.x, 260.0);
    close(rect.y, 160.0);
}

#[test]
fn world_pin_clamps_or_hides_offscreen_and_reports_diagnostics() {
    let scene = scene(
        r#"{"version":1,"name":"pin_offscreen","canvas":{"width":400,"height":400},
        "root_entities":[
            {"id":1,"name":"far","components":{"Transform":{"x":500,"y":500}}}
        ],
        "ui":{"root":{"type":"stack","width":400,"height":400,"children":[
            {"type":"button","name":"pin","label":"P","width":80,"height":40}
        ]}}}"#,
    );
    let mut app = GameApp::from_scene(scene, 5).expect("app builds");
    let mut tree = ui_tree_for(&app).expect("ui tree builds");
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    let target = app.find_named("far").expect("far entity");
    let node = tree.node_by_name("pin").expect("pin node");
    let pin_widget = tree.widget_by_name("pin").expect("pin widget");

    // Default clamp=false hides an offscreen pin and diagnostics report it.
    assert!(tree.set_pin_entity("pin", target, [0.0, 0.0]));
    tree.update_world_pins(&app);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [400.0, 400.0]);
    assert_eq!(diag.pinned_widgets, 1);
    assert_eq!(diag.offscreen_pins, 1);
    assert_eq!(diag.summary().pinned_widgets, 1);
    assert_eq!(diag.summary().offscreen_pins, 1);
    assert!(diag.widgets.iter().all(|row| row.widget != pin_widget));
    assert!(
        diag.warnings.iter().any(|w| w.contains("pin offscreen")),
        "warnings: {:?}",
        diag.warnings
    );

    // Clamping pulls the pin inside the canvas and it becomes hittable.
    assert!(tree.set_pin_anchor("pin", PinAnchor::Center, true));
    tree.update_world_pins(&app);
    let rect = tree.effective_rect(node).expect("effective rect");
    close(rect.x, 320.0);
    close(rect.y, 360.0);
    close(rect.width, 80.0);
    close(rect.height, 40.0);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [400.0, 400.0]);
    assert_eq!(diag.pinned_widgets, 1);
    assert_eq!(diag.offscreen_pins, 0);
    let row = diag
        .widgets
        .iter()
        .find(|row| row.kind == "button")
        .expect("pinned button row");
    close(row.rect[0], 320.0);
    close(row.rect[1], 360.0);
    close(row.rect[2], 80.0);
    close(row.rect[3], 40.0);
    for phase in [TouchPhase::Down, TouchPhase::Up] {
        assert!(tree.apply_touch(touch(360.0, 380.0, phase), app.ui_events_mut()));
    }
    assert_eq!(
        app.ui_events(),
        &[WidgetEvent::Click { widget: pin_widget }]
    );
    app.ui_events_mut().clear();

    // A missing entity hides the pin again.
    assert!(tree.set_pin_entity("pin", StableId(9999), [0.0, 0.0]));
    tree.update_world_pins(&app);
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [400.0, 400.0]);
    assert_eq!(diag.pinned_widgets, 1);
    assert_eq!(diag.offscreen_pins, 1);
}

#[test]
fn pin_api_rejects_unknown_names_and_respects_capacity() {
    let buttons = (0..17)
        .map(|i| format!(r#"{{"type":"button","name":"p{i}","label":"P","width":80,"height":40}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let doc: UiDoc = serde_json::from_str(&format!(
        r#"{{"root":{{"type":"stack","width":400,"height":400,"children":[{buttons}]}}}}"#
    ))
    .expect("doc parses");
    let mut tree = UiTree::from_doc(&doc);
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);

    assert!(!tree.set_pin_point("missing", [10.0, 10.0]));
    assert!(!tree.set_pin_anchor("missing", PinAnchor::Center, true));
    assert!(!tree.clear_pin("missing"));
    assert!(!tree.set_pin_point("p0", [f32::NAN, 0.0]));
    assert!(!tree.set_pin_point("p0", [f32::INFINITY, 0.0]));
    assert!(!tree.set_pin_entity("p0", StableId(1), [f32::NAN, 0.0]));
    assert!(!tree.set_pin_offset("p0", [0.0, f32::NAN]));
    assert!(tree.pins().is_empty());

    for i in 0..16 {
        assert!(
            tree.set_pin_point(&format!("p{i}"), [10.0, 10.0]),
            "pin {i} should fit"
        );
    }
    assert!(!tree.set_pin_point("p16", [10.0, 10.0]));
    assert_eq!(tree.pins().dropped(), 1);
    assert_eq!(tree.pins().len(), 16);
    let node = tree.node_by_name("p0").expect("p0 node");
    assert!(tree.set_pin_offset("p0", [3.0, 4.0]));
    assert_eq!(tree.pins().get(node).expect("p0 pin").offset, [3.0, 4.0]);
    assert!(tree.clear_pin("p0"));
    assert!(!tree.clear_pin("p0"));
    assert_eq!(tree.pins().len(), 15);
    tree.clear_pins();
    assert!(tree.pins().is_empty());
    assert_eq!(tree.pins().dropped(), 0);

    // Point pins project through an explicit view without a live app.
    assert!(tree.set_pin_point("p0", [100.0, 100.0]));
    assert!(tree.set_pin_anchor("p0", PinAnchor::TopLeft, false));
    tree.update_pins_for_view(CameraView::default(), [400.0, 400.0]);
    let rect = tree.effective_rect(node).expect("effective rect");
    close(rect.x, 300.0);
    close(rect.y, 300.0);
}

#[test]
fn pinned_ancestor_shifts_descendants_and_hides_their_subtree() {
    let doc: UiDoc = serde_json::from_str(
        r#"{"root":{"type":"stack","width":400,"height":400,"children":[
            {"type":"stack","name":"group","width":200,"height":200,"children":[
                {"type":"button","name":"child","label":"C","width":80,"height":40}
            ]}
        ]}}"#,
    )
    .expect("doc parses");
    let mut tree = UiTree::from_doc(&doc);
    tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
    let group = tree.node_by_name("group").expect("group node");
    let child = tree.node_by_name("child").expect("child node");
    let raw_child = tree.rect(child as usize).expect("child layout");
    let raw_group = tree.rect(group as usize).expect("group layout");

    // Project the group so its origin moves to the projected point.
    assert!(tree.set_pin_point("group", [100.0, 100.0]));
    assert!(tree.set_pin_anchor("group", PinAnchor::TopLeft, false));
    tree.update_pins_for_view(CameraView::default(), [400.0, 400.0]);
    let moved = tree.effective_rect(group).expect("group rect");
    let shift = [moved.x - raw_group.x, moved.y - raw_group.y];
    let effective = tree.effective_rect(child).expect("child effective rect");
    close(effective.x, raw_child.x + shift[0]);
    close(effective.y, raw_child.y + shift[1]);
    assert_eq!(tree.pin_state(child), (false, shift));

    // Hiding the pinned ancestor hides its whole subtree.
    assert!(tree.set_pin_point("group", [-500.0, -500.0]));
    tree.update_pins_for_view(CameraView::default(), [400.0, 400.0]);
    assert!(tree.pin_state(group).0);
    assert!(tree.pin_state(child).0);
    assert!(tree.effective_rect(group).is_none());
    assert!(tree.effective_rect(child).is_none());
    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [400.0, 400.0]);
    assert_eq!(diag.pinned_widgets, 1);
    assert_eq!(diag.offscreen_pins, 1);
    assert!(diag.widgets.is_empty());
    assert!(
        diag.warnings.iter().any(|w| w.contains("pin offscreen")),
        "warnings: {:?}",
        diag.warnings
    );
}
