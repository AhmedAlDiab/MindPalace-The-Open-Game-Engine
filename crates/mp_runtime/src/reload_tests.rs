use super::*;

#[test]
fn reload_scene_preserves_tick_and_updates_quads() {
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    app.run_ticks(37);
    let mut next = scene();
    next.root_entities[0]
        .components
        .shape_sdf
        .as_mut()
        .unwrap()
        .fill = [0.9, 0.1, 0.2, 1.0];
    app.reload_scene(next).unwrap();
    assert_eq!(app.tick(), 37);
    let expected = Color::new(0.9, 0.1, 0.2, 1.0).to_linear();
    assert!(app.quads().iter().any(|quad| quad.color_rgba == expected));
}

#[test]
fn reload_scene_keeps_the_effect_seed() {
    // One emitter-only entity: every quad in this scene comes from the
    // particle pool, so quad equality is RNG-sequence equality.
    let scene = Scene {
        version: 1,
        name: "fx".into(),
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: vec![mp_schema::EmitterDef {
            entity: 1,
            lifetime: 1.0,
            speed: [20.0, 60.0],
            gravity: [0.0, 0.0],
            start_size: 8.0,
            end_size: 0.0,
            start_color: [1.0, 1.0, 1.0, 1.0],
            end_color: [1.0, 1.0, 1.0, 0.0],
            rate: 0.0,
            burst: 8,
        }],
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 400,
            height: 400,
            background: [0.0; 4],
        },
        root_entities: vec![mp_schema::EntityDef {
            id: Some(1),
            name: None,
            components: Components {
                transform: Some(Transform {
                    x: 100.0,
                    y: 200.0,
                    ..Transform::default()
                }),
                ..Components::default()
            },
        }],
    };
    let mut clean = GameApp::from_scene(scene.clone(), 42).unwrap();
    let mut reloaded = GameApp::from_scene(scene.clone(), 42).unwrap();
    // Reload after ticking: the old bug rebuilt effects with the tick
    // number as the RNG seed instead of the construction seed.
    reloaded.run_ticks(17);
    reloaded.reload_scene(scene).unwrap();
    clean.run_ticks(1);
    reloaded.run_ticks(1);
    let clean_quads = clean.quads();
    assert!(!clean_quads.is_empty(), "the burst must emit particles");
    assert_eq!(clean_quads, reloaded.quads());
}

#[test]
fn reload_scene_rejects_duplicate_ids_without_mutating() {
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    let before = app.canonical_state_string();
    let mut bad = scene();
    bad.root_entities[0].id = Some(1);
    let mut duplicate = bad.root_entities[0].clone();
    duplicate.id = Some(1);
    bad.root_entities.push(duplicate);
    app.host_requests.back = true;
    assert!(app.reload_scene(bad).is_err());
    assert!(app.host_requests.back);
    assert_eq!(before, app.canonical_state_string());
}

#[test]
fn scene_diff_preserves_custom_components() {
    #[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
    struct CustomState(u32);

    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    let id = app.world().ids().next().unwrap();
    let entity = app.entity(id).unwrap();
    app.world_mut()
        .world_mut()
        .insert_one(entity, CustomState(77))
        .unwrap();
    let rng_before = app.rng().state();
    app.run_ticks(12);
    let rng_after = app.rng().state();
    assert_ne!(rng_before, rng_after);
    app.reload_scene(scene()).unwrap();
    assert_eq!(app.tick(), 12);
    assert_eq!(app.rng().state(), rng_after);
    assert_eq!(
        app.world().world().get::<&CustomState>(entity).unwrap().0,
        77
    );
}

#[test]
fn reload_scene_clears_queued_input_and_back_request() {
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    let event = TouchEvent {
        pointer_id: 7,
        x: 10.,
        y: 20.,
        phase: TouchPhase::Down,
        timestamp_us: 1000,
    };
    app.push_touch_event(event);
    app.step();
    app.push_touch_event(event);
    app.host_requests.back = true;
    app.reload_scene(scene()).unwrap();
    assert!(app.touch_events().is_empty());
    assert!(!app.host_requests.back);
    app.step();
    assert!(app.touch_events().is_empty());
}

#[test]
fn reload_scene_preserves_custom_camera_and_resets_when_removed() {
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    let mut with_camera = scene();
    with_camera.root_entities.push(EntityDef {
        id: Some(99),
        name: Some("camera".into()),
        components: Components {
            transform: Some(Transform::default()),
            camera_2d: Some(Camera2D {
                x: 100.0,
                y: 200.0,
                zoom: 2.5,
                pixel_perfect: false,
            }),
            ..Components::default()
        },
    });
    app.reload_scene(with_camera).unwrap();
    assert_eq!(app.camera().x, 100.0);
    assert_eq!(app.camera().y, 200.0);
    assert_eq!(app.camera().zoom, 2.5);

    app.reload_scene(scene()).unwrap();
    assert_eq!(app.camera().x, 540.0);
    assert_eq!(app.camera().y, 1200.0);
    assert_eq!(app.camera().zoom, 1.0);
}
