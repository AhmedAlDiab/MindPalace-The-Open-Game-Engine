//! Unit tests for string-named `InputEvent.target_name` replay dispatch.

use mp_schema::Scene;

use crate::ui::WidgetEvent;
use crate::{GameApp, InputEvent, InputScript, TouchPhase};

use super::run_replay;

#[test]
fn target_name_clicks_named_ui_widget_deterministically() {
    let scene: Scene = serde_json::from_str(
        r#"{
            "version": 1,
            "name": "named-replay",
            "canvas": { "width": 320, "height": 240 },
            "root_entities": [
                { "id": 1, "name": "hero", "components": { "Transform": { "x": 40.0, "y": 55.0 } } }
            ],
            "ui": {
                "root": {
                    "type": "stack",
                    "children": [
                        { "type": "button", "name": "btn_start", "label": "Start" }
                    ]
                }
            }
        }"#,
    )
    .expect("scene");
    let script: InputScript = serde_json::from_str(
        r#"{
            "events": [
                { "tick": 1, "target_name": "btn_start", "phase": "down" }
            ]
        }"#,
    )
    .expect("script");
    assert_eq!(script.events[0].target_name.as_deref(), Some("btn_start"));

    let mut app = GameApp::from_scene(scene, 1).expect("app");
    let start_id = app.ui_widget_id("btn_start").expect("btn_start");
    app.insert_resource::<Option<u16>>(None);
    app.add_fixed_system(crate::FixedStage::Update, |app| {
        let clicked = app.ui_events().iter().find_map(|event| match *event {
            WidgetEvent::Click { widget } => Some(widget),
            _ => None,
        });
        if let Some(widget) = clicked {
            *app.resource_mut::<Option<u16>>().unwrap() = Some(widget);
        }
    });
    run_replay(&mut app, Some(script), 1);
    assert_eq!(
        app.resource::<Option<u16>>().copied().flatten(),
        Some(start_id)
    );
}

#[test]
fn input_event_omits_target_name_when_none_for_locked_hash_compatibility() {
    let event = InputEvent {
        tick: 1,
        target: Some(7),
        target_name: None,
        x: 10.0,
        y: 20.0,
        phase: TouchPhase::Down,
        pointer_id: 0,
        timestamp_us: None,
        key: None,
        pad: None,
        button: None,
        pressed: None,
        axis: None,
        value: None,
    };
    let json = serde_json::to_string(&event).expect("serialize");
    assert!(!json.contains("target_name"), "{json}");
}
