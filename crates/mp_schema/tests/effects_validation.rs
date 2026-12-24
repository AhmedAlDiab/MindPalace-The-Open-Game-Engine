use mp_schema::validate::validate_scene_semantics;
use mp_schema::{
    Canvas, Components, EasingName, EmitterDef, EntityDef, FlipbookDef, InstanceTable, PrefabDef,
    SCENE_VERSION, Scene, TransitionDef, TransitionKindName, TweenDef, TweenPropertyName,
    ValidationReport,
};

fn base_scene(entities: Vec<EntityDef>) -> Scene {
    Scene {
        version: SCENE_VERSION,
        name: "effects-test".to_owned(),
        canvas: Canvas {
            width: 360,
            height: 640,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        root_entities: entities,
    }
}

fn entity(id: Option<u64>) -> EntityDef {
    EntityDef {
        id,
        name: None,
        components: Components::default(),
    }
}

fn valid_emitter(entity: u64) -> EmitterDef {
    EmitterDef {
        entity,
        lifetime: 0.5,
        speed: [0.0, 0.0],
        gravity: [-50.0, 100.0],
        start_size: 4.0,
        end_size: 0.0,
        start_color: [0.0, 0.0, 0.0, 0.0],
        end_color: [1.0, 1.0, 1.0, 1.0],
        rate: 0.0,
        burst: 4,
    }
}

fn valid_flipbook(entity: u64) -> FlipbookDef {
    FlipbookDef {
        entity,
        atlas: "assets/fx.atlas.json".to_owned(),
        frames: vec!["f0".to_owned()],
        fps: 12.0,
        looping: true,
        z_layer: 0.0,
    }
}

fn valid_tween(entity: u64) -> TweenDef {
    TweenDef {
        entity,
        property: TweenPropertyName::Position,
        from: [0.0; 4],
        to: [10.0, 20.0, 0.0, 0.0],
        seconds: 0.0,
        easing: EasingName::Linear,
    }
}

fn check(scene: &Scene) -> ValidationReport {
    let mut report = ValidationReport::default();
    validate_scene_semantics("test.scene.json", scene, &mut report);
    report
}

#[test]
fn effects_accept_explicit_and_auto_assigned_entity_ids() {
    let mut scene = base_scene(vec![entity(Some(10)), entity(None)]);
    // Auto-assigned id for second entity is 1.
    scene.tweens.push(valid_tween(1));
    scene.particle_emitters.push(valid_emitter(10));
    scene.flipbooks.push(valid_flipbook(1));
    scene.transitions.push(TransitionDef {
        kind: TransitionKindName::Fade,
        out_seconds: 0.0,
        in_seconds: 0.25,
    });
    let report = check(&scene);
    assert!(report.is_ok(), "{:?}", report.errors);
}

#[test]
fn effects_reject_missing_target_entity_ids() {
    let mut scene = base_scene(vec![entity(Some(1))]);
    scene.tweens.push(valid_tween(99));
    scene.particle_emitters.push(valid_emitter(99));
    scene.flipbooks.push(valid_flipbook(99));
    let report = check(&scene);
    let paths: Vec<(&str, &str)> = report
        .errors
        .iter()
        .map(|e| (e.path.as_str(), e.code.as_str()))
        .collect();
    assert!(paths.contains(&("$.tweens[0].entity", "MISSING_ENTITY")));
    assert!(paths.contains(&("$.particle_emitters[0].entity", "MISSING_ENTITY")));
    assert!(paths.contains(&("$.flipbooks[0].entity", "MISSING_ENTITY")));
}

#[test]
fn flipbook_rejects_empty_atlas_empty_frames_blank_frame_and_bad_fps_or_z() {
    let mut scene = base_scene(vec![entity(Some(1))]);
    scene.flipbooks.push(FlipbookDef {
        entity: 1,
        atlas: "  ".to_owned(),
        frames: Vec::new(),
        fps: 0.0,
        looping: true,
        z_layer: f32::NAN,
    });
    scene.flipbooks.push(FlipbookDef {
        entity: 1,
        atlas: "ok.atlas.json".to_owned(),
        frames: vec!["ok".to_owned(), " ".to_owned()],
        fps: 4000.0,
        looping: false,
        z_layer: 0.0,
    });
    let report = check(&scene);
    let codes: Vec<(&str, &str)> = report
        .errors
        .iter()
        .map(|e| (e.path.as_str(), e.code.as_str()))
        .collect();
    assert!(codes.contains(&("$.flipbooks[0].atlas", "EMPTY_ASSET_PATH")));
    assert!(codes.contains(&("$.flipbooks[0].frames", "EMPTY_FRAMES")));
    assert!(codes.contains(&("$.flipbooks[0].fps", "INVALID_FPS")));
    assert!(codes.contains(&("$.flipbooks[0].z_layer", "NON_FINITE")));
    assert!(codes.contains(&("$.flipbooks[1].frames[1]", "EMPTY_FRAME")));
    assert!(codes.contains(&("$.flipbooks[1].fps", "INVALID_FPS")));
}

#[test]
fn emitter_and_transition_reject_invalid_bounds() {
    let mut scene = base_scene(vec![entity(Some(1))]);
    scene.particle_emitters.push(EmitterDef {
        entity: 1,
        lifetime: 0.0,
        speed: [50.0, 10.0],
        gravity: [f32::INFINITY, 0.0],
        start_size: -1.0,
        end_size: f32::NAN,
        start_color: [1.5, 0.0, 0.0, 1.0],
        end_color: [0.0, 0.0, 0.0, -0.1],
        rate: -2.0,
        burst: 0,
    });
    scene.transitions.push(TransitionDef {
        kind: TransitionKindName::Fade,
        out_seconds: 0.0,
        in_seconds: 0.0,
    });
    scene.transitions.push(TransitionDef {
        kind: TransitionKindName::Fade,
        out_seconds: -0.1,
        in_seconds: f32::NAN,
    });
    let report = check(&scene);
    let codes: Vec<(&str, &str)> = report
        .errors
        .iter()
        .map(|e| (e.path.as_str(), e.code.as_str()))
        .collect();
    assert!(codes.contains(&("$.particle_emitters[0].lifetime", "INVALID_EMITTER")));
    assert!(codes.contains(&("$.particle_emitters[0].speed", "INVALID_EMITTER")));
    assert!(codes.contains(&("$.particle_emitters[0].gravity", "NON_FINITE")));
    assert!(codes.contains(&("$.particle_emitters[0].start_size", "INVALID_EMITTER")));
    assert!(codes.contains(&("$.particle_emitters[0].end_size", "INVALID_EMITTER")));
    assert!(codes.contains(&("$.particle_emitters[0].rate", "INVALID_EMITTER")));
    assert!(codes.contains(&("$.particle_emitters[0].start_color[0]", "INVALID_COLOR")));
    assert!(codes.contains(&("$.particle_emitters[0].end_color[3]", "INVALID_COLOR")));
    assert!(codes.contains(&("$.transitions[0]", "INVALID_TRANSITION")));
    assert!(codes.contains(&("$.transitions[1].out_seconds", "INVALID_TRANSITION")));
    assert!(codes.contains(&("$.transitions[1].in_seconds", "INVALID_TRANSITION")));
}

#[test]
fn effects_accept_targets_from_expanded_prefab_instances() {
    let mut scene = base_scene(vec![entity(Some(1))]);
    scene.prefabs.insert(
        "t".to_owned(),
        PrefabDef {
            components: Components::default(),
        },
    );
    scene.instances.push(InstanceTable {
        prefab: "t".to_owned(),
        fields: vec!["id".to_owned()],
        rows: vec![vec![serde_json::json!(42)]],
    });
    scene.tweens.push(valid_tween(42));
    scene.particle_emitters.push(valid_emitter(42));
    scene.flipbooks.push(valid_flipbook(42));
    let report = check(&scene);
    assert!(report.is_ok(), "{:?}", report.errors);

    scene.tweens.push(valid_tween(43));
    let report = check(&scene);
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "MISSING_ENTITY" && e.path == "$.tweens[1].entity"),
        "{:?}",
        report.errors
    );
}
