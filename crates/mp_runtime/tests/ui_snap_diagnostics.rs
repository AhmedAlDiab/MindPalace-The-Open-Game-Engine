//! Diagnostics tests verifying dynamic `GameApp` UI mutations appear in `prepare_ui` + `ui_diagnostics_for`.

use mp_runtime::GameApp;
use mp_runtime::ui::{prepare_ui, styled_ui_for, ui_diagnostics_for};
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

#[test]
fn diagnostics_reflect_visibility_disabled_modal_open_scroll_and_names() {
    let mut app = GameApp::from_scene(scene_with_ui(), 1).unwrap();

    // Baseline: closed modal hides `resume_btn`; `secret_btn` is visible.
    let (mut tree, theme, font) = styled_ui_for(&app).unwrap();
    prepare_ui(&mut tree, &app, (320, 480));
    let before = ui_diagnostics_for(&tree, &theme, font, [320.0, 480.0]);
    let before_names: Vec<_> = before
        .widgets
        .iter()
        .filter_map(|w| w.name.as_deref())
        .collect();
    assert!(before_names.contains(&"play_btn"));
    assert!(before_names.contains(&"secret_btn"));
    assert!(!before_names.contains(&"resume_btn"));
    let row_y_before = before
        .widgets
        .iter()
        .find(|w| w.name.as_deref() == Some("row_btn"))
        .unwrap()
        .rect[1];

    // Mutate live UI state through GameApp.
    assert!(app.ui_set_visible("secret_btn", false));
    assert!(app.ui_set_disabled("play_btn", true));
    assert!(app.ui_set_modal_open("pause_modal", true));
    assert!(app.ui_set_scroll_offset("list", 30.0));
    assert!(app.ui_set_label("play_btn", "Paused"));

    let (mut tree2, theme2, font2) = styled_ui_for(&app).unwrap();
    prepare_ui(&mut tree2, &app, (320, 480));
    let after = ui_diagnostics_for(&tree2, &theme2, font2, [320.0, 480.0]);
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
    let row_y_after = after
        .widgets
        .iter()
        .find(|w| w.name.as_deref() == Some("row_btn"))
        .unwrap()
        .rect[1];
    assert!(
        row_y_after < row_y_before,
        "scroll offset must shift row rect"
    );
}
