use mp_runtime::prelude::*;
fn app() -> GameApp {
    GameApp::from_scene(serde_json::from_str(r#"{"name":"anim","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"components":{"Transform":{}}}]}"#).unwrap(),42).unwrap()
}
fn clip(app: &mut GameApp, looping: bool, fps: f32) -> FlipbookClipId {
    app.flipbooks_mut()
        .register_clip(FlipbookClip {
            atlas: "missing".into(),
            frames: vec!["a".into(), "b".into()],
            fps,
            looping,
            z_layer: 0.,
        })
        .unwrap()
}
#[test]
fn complete_carries_time_and_triggers_restart_without_allocating_render_slots() {
    let mut app = app();
    let once = clip(&mut app, false, 120.);
    let idle = clip(&mut app, true, 60.);
    let mut state = AnimState::new(once);
    state.on_complete = Some(1);
    let machine = AnimStateMachine::new()
        .state(0, state)
        .state(1, AnimState::new(idle))
        .transition(1, 9, 0);
    let handle = app.start_animation(StableId(1), machine, 0).unwrap();
    app.set_time_scale(2.);
    app.step();
    assert_eq!(app.anim_sms_mut().state(handle), Ok(1));
    assert_eq!(
        app.anim_events()
            .iter()
            .map(|e| (e.state, e.frame))
            .collect::<Vec<_>>(),
        [(0, 0), (0, 1), (1, 0), (1, 1)]
    );
    app.anim_sms_mut().trigger(handle, 9).unwrap();
    assert_eq!(app.flipbooks_mut().active(), 1);
    app.step();
    assert_eq!(app.anim_events()[0].state, 0);
    assert!(app.stop_animation(handle));
    assert!(!app.stop_animation(handle));
    let replacement = app.start_animation(StableId(1), machine, 0).unwrap();
    assert_eq!(
        app.anim_sms_mut().set_state(handle, 1),
        Err(MotionError::InvalidHandle)
    );
    assert!(app.despawn(StableId(1)));
    assert_eq!(app.flipbooks_mut().active(), 0);
    assert!(!app.stop_animation(replacement));
}
#[test]
fn validation_is_atomic_and_capacity_is_shared_with_legacy_books() {
    let mut scene: mp_schema::Scene = serde_json::from_str(
        r#"{"name":"mixed","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"components":{"Transform":{}}}]}"#,
    )
    .unwrap();
    scene.flipbooks.push(mp_schema::FlipbookDef {
        entity: 1,
        atlas: "missing".into(),
        frames: vec!["a".into()],
        fps: 10.,
        looping: true,
        z_layer: 0.,
    });
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let id = clip(&mut app, true, 60.);
    let mut invalid = AnimState::new(id);
    invalid.speed = 100.;
    assert_eq!(
        app.start_animation(StableId(1), AnimStateMachine::new().state(0, invalid), 0),
        Err(MotionError::InvalidValue)
    );
    assert_eq!(app.flipbooks_mut().active(), 1);
    let machine = AnimStateMachine::new().state(0, AnimState::new(id));
    for _ in 0..31 {
        app.start_animation(StableId(1), machine, 0).unwrap();
    }
    assert_eq!(
        app.start_animation(StableId(1), machine, 0),
        Err(MotionError::Capacity)
    );
    assert_eq!(app.flipbooks_mut().active(), 32);
}

#[test]
fn reload_invalidates_handles_and_clears_pending_events() {
    let mut app = app();
    let id = clip(&mut app, true, 60.);
    let machine = AnimStateMachine::new().state(0, AnimState::new(id));
    let stale = app.start_animation(StableId(1), machine, 0).unwrap();
    app.step();
    assert!(!app.anim_events().is_empty());
    let scene = serde_json::from_str(
        r#"{"name":"next","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"components":{"Transform":{}}}]}"#,
    )
    .unwrap();
    app.reload_scene(scene).unwrap();
    assert!(app.anim_events().is_empty());
    assert_eq!(app.anim_sms_mut().active(), 0);
    let id = clip(&mut app, true, 60.);
    app.start_animation(
        StableId(1),
        AnimStateMachine::new().state(0, AnimState::new(id)),
        0,
    )
    .unwrap();
    assert_eq!(
        app.anim_sms_mut().set_state(stale, 0),
        Err(MotionError::InvalidHandle)
    );
}
