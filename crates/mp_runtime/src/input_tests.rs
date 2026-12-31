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
