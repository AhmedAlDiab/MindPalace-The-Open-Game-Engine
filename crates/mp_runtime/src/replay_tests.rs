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
        hover: false,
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
    assert!(!json.contains("hover"), "{json}");
    assert_eq!(
        json,
        r#"{"tick":1,"target":7,"x":10.0,"y":20.0,"phase":"down","pointer_id":0}"#
    );
}

#[test]
fn hover_wire_format_round_trips_timestamps_and_rejects_conflicting_payloads() {
    for stamp in [None, Some(123)] {
        let mut value = serde_json::json!({"tick":3,"phase":"hover","x":24.5,"y":18.0});
        if let Some(stamp) = stamp {
            value["timestamp_us"] = stamp.into();
        }
        let event: InputEvent = serde_json::from_value(value.clone()).unwrap();
        assert!(event.hover);
        assert_eq!(event.phase, TouchPhase::Move);
        assert_eq!(event.timestamp_us, stamp);
        assert_eq!(serde_json::to_value(&event).unwrap(), value);
        let script: InputScript = serde_json::from_value(serde_json::json!({
            "events": [value.clone()]
        }))
        .unwrap();
        let reparsed: InputScript =
            serde_json::from_str(&script.to_json_pretty().unwrap()).unwrap();
        assert_eq!(script, reparsed);
        for (field, payload) in [
            ("target", serde_json::json!(1)),
            ("target_name", serde_json::json!("play")),
            ("pointer_id", serde_json::json!(0)),
            ("key", serde_json::json!("KeyW")),
            ("pad", serde_json::json!(0)),
            ("button", serde_json::json!("south")),
            ("pressed", serde_json::json!(false)),
            ("axis", serde_json::json!("left_x")),
            ("value", serde_json::json!(0.0)),
            ("hover", serde_json::json!(true)),
        ] {
            let mut invalid = value.clone();
            invalid[field] = payload;
            assert!(
                serde_json::from_value::<InputEvent>(invalid).is_err(),
                "{field}"
            );
        }
        for field in ["x", "y"] {
            let mut invalid = value.clone();
            invalid.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<InputEvent>(invalid).is_err());
        }
        for coordinate in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut invalid = event.clone();
            invalid.x = coordinate;
            assert!(serde_json::to_string(&invalid).is_err());
            invalid.x = event.x;
            invalid.y = coordinate;
            assert!(serde_json::to_string(&invalid).is_err());
        }
    }
    for invalid in [
        r#"{"tick":0,"phase":"hover","x":null,"y":0}"#,
        r#"{"tick":0,"phase":"hover","x":1e100,"y":0}"#,
    ] {
        assert!(serde_json::from_str::<InputEvent>(invalid).is_err());
    }
}

#[test]
fn replay_hover_applies_at_exact_ticks_without_touch_click_or_player_motion() {
    let scene: Scene = serde_json::from_str(
        r#"{
        "version":1,"name":"hover","canvas":{"width":320,"height":240},
        "root_entities":[{"id":1,"name":"player","components":{"Transform":{"x":7,"y":8}}}],
        "ui":{"root":{"type":"button","name":"play","label":"Play","width":320,"height":240}}
    }"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    app.on_key_down("KeyW");
    app.set_held_action("jump", true);
    let script: InputScript = serde_json::from_str(
        r#"{"events":[
        {"tick":0,"phase":"hover","x":1,"y":2},
        {"tick":0,"phase":"hover","x":3,"y":4},
        {"tick":2,"phase":"hover","x":5,"y":6},
        {"tick":2,"phase":"hover","x":9,"y":10},
        {"tick":4,"phase":"hover","x":11,"y":12}
    ]}"#,
    )
    .unwrap();
    let mut replay = super::Replay::new(&mut app, Some(script));
    assert_eq!(app.cursor_pos(), Some([3.0, 4.0]));
    for expected in [[3.0, 4.0], [9.0, 10.0], [9.0, 10.0], [11.0, 12.0]] {
        replay.step(&mut app);
        assert_eq!(app.cursor_pos(), Some(expected));
        assert!(app.touch_events().is_empty());
        assert!(app.ui_events().is_empty());
        assert!(app.is_key_down("KeyW"));
        assert!(app.is_action_held("jump"));
        let transform = app.world_transform(mp_core::StableId(1)).unwrap();
        assert_eq!([transform.x, transform.y], [7.0, 8.0]);
    }
}

#[test]
fn advanced_replay_skips_tick_zero_hover_but_preserves_legacy_input() {
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"advanced-hover","canvas":{"width":64,"height":64},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    app.run_ticks(10);
    app.on_cursor_move(7.0, 8.0);
    let script: InputScript = serde_json::from_str(
        r#"{"events":[
        {"tick":0,"phase":"hover","x":1,"y":2},
        {"tick":0,"phase":"key_down","key":"KeyW"},
        {"tick":12,"phase":"hover","x":9,"y":10}
    ]}"#,
    )
    .unwrap();
    let mut replay = super::Replay::new(&mut app, Some(script));
    assert_eq!(app.tick(), 10);
    assert_eq!(app.cursor_pos(), Some([7.0, 8.0]));
    assert!(app.is_key_down("KeyW"));
    assert!(app.touch_events().is_empty());
    assert!(app.ui_events().is_empty());
    for (tick, expected) in [(11, [7.0, 8.0]), (12, [9.0, 10.0])] {
        replay.step(&mut app);
        assert_eq!(app.tick(), tick);
        assert_eq!(app.cursor_pos(), Some(expected));
        assert!(app.is_key_down("KeyW"));
        assert!(app.touch_events().is_empty());
        assert!(app.ui_events().is_empty());
    }
}

#[test]
fn input_event_defaults_missing_numbers_but_rejects_explicit_null() {
    let event: InputEvent = serde_json::from_str(r#"{"tick":1,"phase":"down"}"#).unwrap();
    assert!(!event.hover);
    assert_eq!(event.phase, TouchPhase::Down);
    assert_eq!([event.x, event.y], [0.0, 0.0]);
    assert_eq!(event.pointer_id, 0);
    assert_eq!(
        serde_json::to_string(&event).unwrap(),
        r#"{"tick":1,"target":null,"x":0.0,"y":0.0,"phase":"down","pointer_id":0}"#
    );
    for phase in ["down", "hover"] {
        let valid = serde_json::json!({"tick":1,"phase":phase,"x":1,"y":2});
        assert!(serde_json::from_value::<InputEvent>(valid.clone()).is_ok());
        for field in ["x", "y", "pointer_id"] {
            let mut invalid = valid.clone();
            invalid[field] = serde_json::Value::Null;
            assert!(
                serde_json::from_value::<InputEvent>(invalid).is_err(),
                "{phase}: {field}"
            );
        }
    }
}
