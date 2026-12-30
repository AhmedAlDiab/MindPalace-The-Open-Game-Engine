use super::*;
use mp_runtime::GameApp;
use mp_schema::{Canvas, Components, EntityDef, SCENE_VERSION, Scene, Transform};

fn sample_app() -> GameApp {
    let scene = Scene {
        version: SCENE_VERSION,
        name: "until_test".into(),
        demo_motion: false,
        canvas: Canvas {
            width: 320,
            height: 240,
            background: [0.0; 4],
        },
        root_entities: vec![EntityDef {
            id: Some(1),
            name: Some("player".into()),
            components: Components {
                transform: Some(Transform {
                    x: 100.0,
                    y: 20.0,
                    ..Transform::default()
                }),
                ..Components::default()
            },
        }],
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    };
    GameApp::from_scene(scene, 1).expect("app builds")
}

#[test]
fn parses_and_evaluates_eq_and_ne_predicates() {
    let app = sample_app();
    let snap = app.snapshot();

    let eq = UntilPredicate::parse("player.Transform.x==100").unwrap();
    assert!(eq.matches(&snap));

    let ne = UntilPredicate::parse("player.Transform.x!=50").unwrap();
    assert!(ne.matches(&snap));

    let miss = UntilPredicate::parse("player.Transform.x==999").unwrap();
    assert!(!miss.matches(&snap));
}

#[test]
fn rejects_malformed_predicates() {
    for bad in [
        "",
        "player.Transform==1",
        "player.Transform.x=100",
        "player.Transform.x==",
        ".Transform.x==1",
    ] {
        assert!(UntilPredicate::parse(bad).is_err(), "should fail: {bad:?}");
    }
}
