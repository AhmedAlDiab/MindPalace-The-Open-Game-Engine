use super::*;

#[test]
fn typed_touch_is_ingested_at_tick_boundary() {
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    app.push_touch_event(TouchEvent {
        pointer_id: 7,
        x: 10.0,
        y: 20.0,
        phase: TouchPhase::Down,
        timestamp_us: 1_000,
    });
    assert!(app.touch_events().is_empty());
    app.step();
    assert_eq!(app.touch_events().len(), 1);
    assert_eq!(app.touch_events()[0].pointer_id, 7);
}

#[test]
fn replay_script_carries_pointer_id() {
    let script: InputScript =
        serde_json::from_str(r#"{"events":[{"tick":1,"x":1.0,"y":2.0,"pointer_id":5}]}"#).unwrap();
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    app.set_input_script(script);
    app.step();
    assert_eq!(app.touch_events().len(), 1);
    assert_eq!(app.touch_events()[0].pointer_id, 5);
}

#[test]
fn replay_timestamps_default_to_the_tick_and_accept_an_override() {
    let script: InputScript = serde_json::from_str(
        r#"{"events":[
                {"tick":3,"x":0.0,"y":0.0,"pointer_id":0},
                {"tick":4,"x":0.0,"y":0.0,"pointer_id":1,"timestamp_us":123}
            ]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    app.set_input_script(script);
    let mut seen = Vec::new();
    for _ in 0..4 {
        app.step();
        seen.extend(app.touch_events().iter().map(|event| event.timestamp_us));
    }
    // Omitted stamps stay deterministic (the tick IS the time); an explicit
    // one wins so a script can model a sub-tick delay.
    assert_eq!(seen, vec![3 * 1_000_000 / 60, 123]);
}

#[test]
fn installed_and_direct_hover_leave_touch_and_held_state_untouched() {
    let scene: mp_schema::Scene = serde_json::from_str(
        r#"{
        "version":1,"name":"hover","canvas":{"width":320,"height":240},
        "root_entities":[{"id":1,"name":"player","components":{"Transform":{"x":7,"y":8}}}]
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
        {"tick":2,"phase":"hover","x":9,"y":10}
    ]}"#,
    )
    .unwrap();
    let direct = script.events[0].clone();
    app.set_input_script(script);
    assert_eq!(app.cursor_pos(), Some([3.0, 4.0]));
    for expected in [[3.0, 4.0], [9.0, 10.0], [9.0, 10.0]] {
        app.step();
        assert_eq!(app.cursor_pos(), Some(expected));
        assert!(app.touch_events().is_empty());
        assert!(app.ui_events().is_empty());
        assert!(app.is_key_down("KeyW"));
        assert!(app.is_action_held("jump"));
        let transform = app.world_transform(mp_core::StableId(1)).unwrap();
        assert_eq!([transform.x, transform.y], [7.0, 8.0]);
    }
    app.push_replay_event(direct.clone());
    assert_eq!(app.cursor_pos(), Some([1.0, 2.0]));
    app.step();
    assert!(app.touch_events().is_empty());
    let mut legacy = direct;
    legacy.hover = false;
    app.push_replay_event(legacy);
    app.step();
    assert_eq!(app.touch_events().len(), 1);
    assert_eq!(app.touch_events()[0].phase, TouchPhase::Move);
}

#[test]
fn rejected_label_counter_saturates_without_affecting_miss_or_queue_counters() {
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    app.dropped_labels = u32::MAX - 1;
    let text = "x".repeat(97);
    for _ in 0..2 {
        assert!(!app.ui_set_label("missing", &text));
        assert_eq!(app.dropped_labels(), u32::MAX);
        assert_eq!(app.missed_name_lookups(), 0);
        assert_eq!(app.ui_mutations().dropped(), 0);
        assert!(app.ui_mutations().is_empty());
    }
    app.reset_dropped_labels();
    assert_eq!(app.dropped_labels(), 0);
}
