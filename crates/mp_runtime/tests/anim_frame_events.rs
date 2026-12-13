use mp_runtime::prelude::*;
fn setup(fps: f32) -> (GameApp, AnimStateMachine) {
    let scene = serde_json::from_str(r#"{"name":"anim","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"components":{"Transform":{}}}]}"#).unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let id = app
        .flipbooks_mut()
        .register_clip(FlipbookClip {
            atlas: "missing".into(),
            frames: vec!["a".into(), "b".into(), "c".into()],
            fps,
            looping: true,
            z_layer: 0.,
        })
        .unwrap();
    (
        app,
        AnimStateMachine::new().state(0, AnimState::new(id).marker(0, 10).marker(2, 12)),
    )
}
#[test]
fn entry_crossed_and_wrapped_frames_survive_until_next_motion_phase() {
    let (mut app, machine) = setup(180.);
    app.start_animation(StableId(1), machine, 0).unwrap();
    app.step();
    // The Q32 period rounds up, so the third boundary is crossed next tick.
    assert_eq!(
        app.anim_events()
            .iter()
            .map(|e| e.frame)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert_eq!(app.anim_events()[0].tag, Some(10));
    assert_eq!(app.anim_events()[2].tag, Some(12));
    fn observe(app: &mut GameApp) {
        assert_eq!(app.anim_events().len(), 3);
    }
    app.add_unscaled_system(observe);
    app.set_time_scale(0.);
    app.step();
    assert!(app.anim_events().is_empty());
}
#[test]
fn event_overflow_counts_every_dropped_boundary_and_freeze_does_not_repeat_entry() {
    let (mut app, machine) = setup(3840.);
    for _ in 0..32 {
        app.start_animation(StableId(1), machine, 0).unwrap();
    }
    app.set_time_scale(4.);
    app.step();
    assert_eq!(app.anim_events().len(), 128);
    assert_eq!(app.dropped_anim_events(), 32 * 257 - 128);
    app.set_time_scale(0.);
    app.step();
    assert!(app.anim_events().is_empty());
    assert_eq!(app.dropped_anim_events(), 32 * 257 - 128);
}
