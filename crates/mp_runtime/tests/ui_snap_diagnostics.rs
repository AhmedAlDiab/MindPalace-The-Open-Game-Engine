//! Diagnostics tests verifying dynamic `GameApp` UI mutations appear in `prepare_ui` + `ui_diagnostics_for`.

use mp_platform::SafeAreaInsets;
use mp_runtime::GameApp;
use mp_runtime::ui::{
    MAX_PINS, MAX_WIDGET_NAME_BYTES, UiDiagnostics, UiTheme, UiTree, diagnose_ui, prepare_ui,
    styled_ui_for, ui_diagnostics_for,
};
use mp_schema::{Canvas, Scene, UiDoc};

fn scene_with_ui() -> Scene {
    let ui: UiDoc = serde_json::from_str(
        r#"{
            "root": {
                "type": "stack",
                "direction": "column",
                "gap": 8,
                "children": [
                    { "type": "button", "name": "play_btn", "label": "Play", "width": 160, "height": 48 },
                    { "type": "button", "name": "secret_btn", "label": "Secret", "width": 160, "height": 48 },
                    {
                        "type": "scroll",
                        "name": "list",
                        "width": 160,
                        "height": 80,
                        "max_offset": 120,
                        "children": [
                            { "type": "button", "name": "row_btn", "label": "Row", "width": 140, "height": 40 }
                        ]
                    },
                    {
                        "type": "modal",
                        "name": "pause_modal",
                        "open": false,
                        "children": [
                            { "type": "button", "name": "resume_btn", "label": "Resume", "width": 120, "height": 40 }
                        ]
                    }
                ]
            }
        }"#,
    )
    .expect("ui parses");
    Scene {
        version: 1,
        name: "mut_diag".into(),
        demo_motion: false,
        canvas: Canvas {
            width: 320,
            height: 480,
            background: [0.0; 4],
        },
        root_entities: Vec::new(),
        ui: Some(ui),
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    }
}

fn rect_for(diag: &UiDiagnostics, name: &str) -> [f32; 4] {
    diag.widgets
        .iter()
        .find(|w| w.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("missing widget {name}"))
        .rect
}

#[test]
fn diagnostics_reflect_isolated_scroll_and_ui_mutations() {
    let mut app = GameApp::from_scene(scene_with_ui(), 1).unwrap();
    let diagnostics = |app: &GameApp| {
        let (mut tree, theme, font) = styled_ui_for(app).unwrap();
        prepare_ui(&mut tree, app, (320, 480));
        ui_diagnostics_for(&tree, &theme, font, [320.0, 480.0])
    };

    // Baseline: closed modal hides `resume_btn`; `secret_btn` is visible.
    let before = diagnostics(&app);
    let before_names: Vec<_> = before
        .widgets
        .iter()
        .filter_map(|w| w.name.as_deref())
        .collect();
    assert!(before_names.contains(&"play_btn"));
    assert!(before_names.contains(&"secret_btn"));
    assert!(!before_names.contains(&"resume_btn"));
    let row_before = rect_for(&before, "row_btn");

    // Scroll offset alone shifts the row rect by exactly -30, no sibling hidden.
    assert!(app.ui_set_scroll_offset("list", 30.0));
    let scrolled = diagnostics(&app);
    let row_scrolled = rect_for(&scrolled, "row_btn");
    assert!((row_scrolled[0] - row_before[0]).abs() < 1e-4);
    assert!((row_scrolled[2] - row_before[2]).abs() < 1e-4);
    assert!((row_scrolled[3] - row_before[3]).abs() < 1e-4);
    assert!(
        (row_scrolled[1] - (row_before[1] - 30.0)).abs() < 1e-4,
        "scroll offset must shift row y by -30: {row_before:?} -> {row_scrolled:?}"
    );

    // Mutate remaining live UI state through GameApp.
    assert!(app.ui_set_visible("secret_btn", false));
    assert!(app.ui_set_disabled("play_btn", true));
    assert!(app.ui_set_modal_open("pause_modal", true));
    assert!(app.ui_set_label("play_btn", "Paused"));
    let after = diagnostics(&app);
    let after_names: Vec<_> = after
        .widgets
        .iter()
        .filter_map(|w| w.name.as_deref())
        .collect();
    assert!(!after_names.contains(&"secret_btn"));
    assert!(after_names.contains(&"resume_btn"));
    assert!(
        after
            .widgets
            .iter()
            .find(|w| w.name.as_deref() == Some("play_btn"))
            .unwrap()
            .disabled
    );
    assert_eq!(
        after
            .widgets
            .iter()
            .find(|w| w.name.as_deref() == Some("pause_modal"))
            .unwrap()
            .open,
        Some(true)
    );
}

#[test]
fn summary_exposes_dropped_names_and_dropped_pins_only_when_nonzero() {
    let clean: UiDoc = serde_json::from_value(serde_json::json!({
        "root": {"type": "button", "name": "play", "label": "Play", "width": 100, "height": 48}
    }))
    .unwrap();
    let mut tree = UiTree::from_doc(&clean);
    tree.update([320.0, 480.0], SafeAreaInsets::ZERO);
    let clean_summary =
        serde_json::to_value(diagnose_ui(&tree, &UiTheme::DARK, None, [320.0, 480.0]).summary())
            .unwrap();
    assert!(clean_summary.get("dropped_names").is_none());
    assert!(clean_summary.get("dropped_pins").is_none());

    let mut children: Vec<_> = (0..=MAX_PINS)
        .map(|i| {
            serde_json::json!({
                "type": "button",
                "name": format!("pin_{i}"),
                "label": "B",
                "width": 100,
                "height": 20
            })
        })
        .collect();
    children.push(serde_json::json!({
        "type": "button",
        "name": "x".repeat(MAX_WIDGET_NAME_BYTES + 1),
        "label": "B",
        "width": 100,
        "height": 20
    }));
    let dirty: UiDoc = serde_json::from_value(serde_json::json!({
        "root": {"type": "stack", "children": children}
    }))
    .unwrap();
    let mut tree = UiTree::from_doc(&dirty);
    tree.update([320.0, 480.0], SafeAreaInsets::ZERO);
    for i in 0..MAX_PINS {
        assert!(tree.set_pin_point(&format!("pin_{i}"), [10.0, 10.0]));
    }
    assert!(!tree.set_pin_point(&format!("pin_{MAX_PINS}"), [10.0, 10.0]));

    let diag = diagnose_ui(&tree, &UiTheme::DARK, None, [320.0, 480.0]);
    assert_eq!(diag.dropped_names, 1);
    assert_eq!(diag.dropped_pins, 1);
    let summary = serde_json::to_value(diag.summary()).unwrap();
    assert_eq!(summary["dropped_names"], 1);
    assert_eq!(summary["dropped_pins"], 1);
}

#[test]
fn modal_in_scrolled_container_ignores_inherited_scroll_offset() {
    let doc: UiDoc = serde_json::from_str(
        r#"{
            "root": {
                "type": "scroll",
                "name": "list",
                "width": 200,
                "height": 120,
                "max_offset": 120,
                "children": [
                    { "type": "button", "name": "row", "label": "Row", "width": 180, "height": 40 },
                    {
                        "type": "modal",
                        "name": "popup",
                        "open": true,
                        "children": [
                            { "type": "button", "name": "inside", "label": "Inside", "width": 100, "height": 40 }
                        ]
                    }
                ]
            }
        }"#,
    )
    .expect("ui parses");
    let mut tree = UiTree::from_doc(&doc);
    tree.update([320.0, 480.0], SafeAreaInsets::ZERO);
    assert!(tree.set_scroll_offset("list", 30.0));
    let row = tree.node_by_name("row").expect("row node");
    let popup = tree.node_by_name("popup").expect("popup node");
    let inside = tree.node_by_name("inside").expect("inside node");

    // Ordinary scroll child inherits the container's 30px scroll offset.
    assert!((tree.scroll_offset_for(row) - 30.0).abs() < 1e-4);
    let row_raw = tree.rect(row as usize).expect("row layout");
    let row_display = tree.display_rect(row).expect("row display");
    assert!((row_display.y - (row_raw.y - 30.0)).abs() < 1e-4);

    // Modal and its descendants detach from ancestor scroll (raw layout rects).
    assert_eq!(tree.scroll_offset_for(popup), 0.0);
    assert_eq!(tree.scroll_offset_for(inside), 0.0);
    let popup_raw = tree.rect(popup as usize).expect("popup layout");
    let popup_display = tree.display_rect(popup).expect("popup display");
    assert!((popup_display.y - popup_raw.y).abs() < 1e-4);
    let inside_raw = tree.rect(inside as usize).expect("inside layout");
    let inside_display = tree.display_rect(inside).expect("inside display");
    assert!((inside_display.y - inside_raw.y).abs() < 1e-4);
}

#[test]
fn source_less_missing_fonts_follow_live_render_eligibility_without_a_hud() {
    let scene = serde_json::from_str(
        r#"{
        "version":1,"name":"missing-font","canvas":{"width":320,"height":240},
        "root_entities":[{"id":1,"components":{"Transform":{},"TextMsdf":{
            "font":"fonts/unloaded.msdf.json","text":"HELLO"}}}]
    }"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    let id = mp_core::StableId(1);
    let mut tree = None;
    for _ in 0..3 {
        app.present_headless_ui(&mut tree);
        assert!(tree.is_none());
        assert!(app.quads().is_empty());
        assert_eq!(app.missing_text_fonts(), 1);
    }
    assert!(app.set_visible(id, false));
    assert_eq!(app.missing_text_fonts(), 0);
    assert!(app.set_visible(id, true));
    assert!(app.set_text(id, ""));
    assert_eq!(app.missing_text_fonts(), 0);
    assert!(app.set_text(id, "HELLO"));
    for alpha in [0.0, -1.0, f32::NAN] {
        app.update_component::<mp_schema::TextMsdf, _>(id, |text| text.color[3] = alpha)
            .unwrap();
        assert_eq!(app.missing_text_fonts(), 0);
    }
    app.update_component::<mp_schema::TextMsdf, _>(id, |text| text.color[3] = 1.0)
        .unwrap();
    for scale in [0.0, f32::NAN, f32::INFINITY] {
        for x_axis in [false, true] {
            app.update_component::<mp_schema::Transform, _>(id, |transform| {
                transform.scale_x = if x_axis { scale } else { 1.0 };
                transform.scale_y = if x_axis { 1.0 } else { scale };
            })
            .unwrap();
            assert_eq!(app.missing_text_fonts(), 0);
        }
    }
    app.update_component::<mp_schema::Transform, _>(id, |transform| {
        transform.scale_x = -1.0;
        transform.scale_y = 1.0;
    })
    .unwrap();
    assert_eq!(app.missing_text_fonts(), 1);
    app.update_component::<mp_schema::TextMsdf, _>(id, |text| {
        text.font = "fonts/dynamically-changed.msdf.json".into();
    })
    .unwrap();
    assert_eq!(app.missing_text_fonts(), 1);
    let mut diag = UiDiagnostics::default();
    diag.include_runtime(&app);
    assert_eq!(diag.missing_text_fonts, 1);
    assert_eq!(diag.warnings.len(), 1);
    assert!(diag.widgets.is_empty());
    assert_eq!(
        serde_json::to_value(diag.summary()).unwrap()["missing_text_fonts"],
        1
    );
    assert!(app.set_visible(id, false));
    diag.include_runtime(&app);
    assert_eq!(diag.missing_text_fonts, 0);
    assert!(diag.warnings.is_empty());
}

#[test]
fn runtime_diagnostics_aggregate_once_cap_warnings_and_omit_zero_counters() {
    let mut scene = scene_with_ui();
    scene.root_entities = serde_json::from_value(serde_json::json!([
        {"id":1,"components":{"Transform":{},"TextMsdf":{"font":"missing","text":"HELLO"}}},
        {"id":2,"components":{"Transform":{},"TextMsdf":{"font":"other","text":"HELLO"}}}
    ]))
    .unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    assert!(!app.ui_set_label("play_btn", &"x".repeat(97)));
    let mut diag = UiDiagnostics::default();
    for _ in 0..4 {
        diag.include_runtime(&app);
        assert_eq!(diag.missing_text_fonts, 2);
        assert_eq!(diag.dropped_labels, 1);
        assert_eq!(diag.warnings.len(), 1);
    }
    for value in [
        serde_json::to_value(&diag).unwrap(),
        serde_json::to_value(diag.summary()).unwrap(),
    ] {
        assert_eq!(value["missing_text_fonts"], 2);
        assert_eq!(value["dropped_labels"], 1);
    }
    diag.warnings = (0..15).map(|i| format!("warning {i}")).collect();
    for _ in 0..3 {
        diag.include_runtime(&app);
        assert_eq!(diag.warnings.len(), 16);
    }
    assert_eq!(diag.summary().warnings.len(), 4);
    diag.warnings = (0..16).map(|i| format!("warning {i}")).collect();
    diag.include_runtime(&app);
    assert_eq!(diag.warnings.len(), 16);
    assert_eq!(diag.missing_text_fonts, 2);
    app.set_visible(mp_core::StableId(1), false);
    app.set_visible(mp_core::StableId(2), false);
    app.reset_dropped_labels();
    diag.include_runtime(&app);
    for value in [
        serde_json::to_value(&diag).unwrap(),
        serde_json::to_value(diag.summary()).unwrap(),
    ] {
        assert!(value.get("missing_text_fonts").is_none());
        assert!(value.get("dropped_labels").is_none());
    }
}
