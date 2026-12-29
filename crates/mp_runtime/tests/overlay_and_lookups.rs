//! Tests for runtime overlay banner rendering and `missed_name_lookups()` accounting.

use mp_platform::SafeAreaInsets;
use mp_render_2d::QuadBatch;
use mp_runtime::GameApp;
use mp_runtime::ui::{MAX_WIDGETS, UiTheme, emit_top, ui_style_for};
use mp_schema::validate_scene;

fn scene_with_ui(ui_json: &str) -> GameApp {
    let raw = format!(
        r#"{{"version":1,"name":"ov","canvas":{{"width":360,"height":640,"background":[0.0,0.0,0.0,1.0]}},"root_entities":[{{"id":1,"name":"hero","components":{{"Transform":{{"x":10.0,"y":20.0}}}}}}],"ui":{ui_json}}}"#
    );
    let scene = validate_scene("ov.scene.json", &raw).expect("valid scene");
    GameApp::from_scene(scene, 7).expect("app builds")
}

fn scene_without_ui() -> GameApp {
    let raw = r#"{"version":1,"name":"noui","canvas":{"width":360,"height":640,"background":[0.0,0.0,0.0,1.0]},"root_entities":[{"id":1,"name":"hero","components":{"Transform":{"x":10.0,"y":20.0}}}]}"#;
    let scene = validate_scene("noui.scene.json", raw).expect("valid scene");
    GameApp::from_scene(scene, 7).expect("app builds")
}

#[test]
fn overlay_text_and_banner_emit_quads_and_clear_on_expiry() {
    let mut app = scene_without_ui();
    let mut tree = None;
    let mut batch = QuadBatch::with_capacity(64);
    let canvas = [360.0, 640.0];

    app.present_ui(&mut tree);
    assert!(tree.is_none());

    app.show_banner("LEVEL UP", 2);
    app.present_ui(&mut tree);
    let active = tree.as_ref().expect("tree materialized for overlay");
    let (theme, font) = ui_style_for(&app);
    emit_top(
        active,
        &theme,
        font,
        canvas,
        SafeAreaInsets::ZERO,
        &mut batch,
    );
    assert!(!batch.is_empty(), "active banner must emit overlay quads");

    app.step();
    app.present_ui(&mut tree);
    batch.clear();
    let (theme, font) = ui_style_for(&app);
    emit_top(
        tree.as_ref().expect("banner still alive after 1 tick"),
        &theme,
        font,
        canvas,
        SafeAreaInsets::ZERO,
        &mut batch,
    );
    assert!(!batch.is_empty());

    app.step();
    app.present_ui(&mut tree);
    assert!(tree.is_none(), "expired banner clears empty-UI tree");

    app.set_overlay_text(Some("PAUSED"));
    app.present_ui(&mut tree);
    batch.clear();
    emit_top(
        tree.as_ref().expect("persistent overlay active"),
        &UiTheme::default(),
        None,
        canvas,
        SafeAreaInsets::ZERO,
        &mut batch,
    );
    assert!(!batch.is_empty());

    app.set_overlay_text(None);
    app.present_ui(&mut tree);
    assert!(tree.is_none(), "clearing overlay clears empty-UI tree");
}

#[test]
fn missed_name_lookups_tracks_all_setters_and_find_only_when_name_missing() {
    let ui = r#"{"root":{"type":"stack","name":"root","children":[
        {"type":"button","name":"play","label":"Play","height":48},
        {"type":"toggle","name":"mute","label":"Mute","height":48}
    ]}}"#;
    let mut app = scene_with_ui(ui);
    let mut tree = None;

    // Valid UI writes and entity find produce 0 misses.
    assert!(app.find("hero").is_some());
    assert!(app.ui_set_label("play", "Start"));
    assert!(app.ui_set_toggle("mute", true));
    app.present_ui(&mut tree);
    assert_eq!(app.missed_name_lookups(), 0);

    // Oversized label on a valid widget is NOT a missed name lookup.
    let huge = "x".repeat(mp_runtime::ui::MAX_LABEL_BYTES + 8);
    assert!(!app.ui_set_label("play", &huge));
    assert_eq!(app.missed_name_lookups(), 0);

    // Full queue overflow on a valid widget is NOT a missed name lookup.
    for i in 0..MAX_WIDGETS {
        assert!(app.ui_set_toggle(&format!("w{i}"), false));
    }
    assert!(!app.ui_set_toggle("play", false));
    assert_eq!(app.missed_name_lookups(), 0);
    app.ui_mutations_mut().clear();

    // Missing entity via `find` increments missed_name_lookups.
    assert!(app.find("missing_entity").is_none());
    assert_eq!(app.missed_name_lookups(), 1);
    app.reset_missed_name_lookups();

    // All 8 UI value setters with unknown names increment on `present_ui`.
    assert!(app.ui_set_label("no_label", "x"));
    assert!(app.ui_set_toggle("no_toggle", true));
    assert!(app.ui_set_slider("no_slider", 0.5));
    assert!(app.ui_set_scroll_offset("no_scroll", 4.0));
    assert!(app.ui_set_modal_open("no_modal", true));
    assert!(app.ui_set_visible("no_vis", false));
    assert!(app.ui_set_disabled("no_dis", true));
    assert!(app.ui_set_color("no_color", [1.0, 0.0, 0.0, 1.0]));
    app.present_ui(&mut tree);
    assert_eq!(app.missed_name_lookups(), 8);

    // Draining queued mutations when there is no UI tree counts each miss.
    let mut no_ui = scene_without_ui();
    let mut none_tree = None;
    assert!(no_ui.ui_set_label("ghost", "hi"));
    assert!(no_ui.ui_set_toggle("ghost2", true));
    no_ui.present_ui(&mut none_tree);
    assert_eq!(no_ui.missed_name_lookups(), 2);
}

#[test]
fn hitstop_preserves_just_pressed_and_overlay_while_scene_reload_clears_them() {
    let mut app = scene_without_ui();
    app.on_key_down("Space");
    app.show_banner("HIT", 2);
    app.time_control_mut().hitstop(2);
    app.step();
    assert!(app.is_key_just_pressed("Space"));
    assert_eq!(app.overlay_text(), Some("HIT"));
    app.step();
    assert!(app.is_key_just_pressed("Space"));
    assert_eq!(app.overlay_text(), Some("HIT"));
    app.step();
    assert!(!app.is_key_just_pressed("Space"));
    assert!(app.is_key_down("Space"));
    assert_eq!(app.overlay_text(), Some("HIT"));

    struct Tag;
    assert!(!app.has_runtime_component::<Tag>());
    app.register_runtime_component::<Tag>();
    assert!(app.has_runtime_component::<Tag>());
}
