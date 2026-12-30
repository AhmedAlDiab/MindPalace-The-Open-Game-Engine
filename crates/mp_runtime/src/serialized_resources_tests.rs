use super::*;
use mp_schema::{Canvas, SCENE_VERSION, Scene};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Progression {
    coins: u32,
    level: u8,
}

fn empty_scene(name: &str) -> Scene {
    Scene {
        version: SCENE_VERSION,
        name: name.into(),
        demo_motion: false,
        canvas: Canvas {
            width: 320,
            height: 240,
            background: [0.0; 4],
        },
        root_entities: Vec::new(),
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    }
}

#[test]
fn unregistered_app_omits_resources_key_and_registered_round_trips() {
    let plain = GameApp::from_scene(empty_scene("plain"), 1).unwrap();
    let plain_json = plain.dump_state_string(false);
    assert!(!plain_json.contains("\"resources\""));
    assert!(plain.snapshot().resources.is_empty());

    let mut app = GameApp::from_scene(empty_scene("a"), 1).unwrap();
    app.register_serialized_resource::<Progression>("progression");
    app.insert_resource(Progression {
        coins: 42,
        level: 3,
    });

    let snap = app.snapshot();
    assert_eq!(
        snap.resources.get("progression"),
        Some(&serde_json::json!({ "coins": 42, "level": 3 }))
    );
    let dumped = app.dump_state_string(false);
    assert!(dumped.contains("\"resources\""));

    // Survives scene swap cleanly.
    app.reload_scene(empty_scene("b")).unwrap();
    assert_eq!(
        app.resource::<Progression>(),
        Some(&Progression {
            coins: 42,
            level: 3
        })
    );

    // Restores into a fresh app with the resource registered.
    let mut fresh = GameApp::from_scene(empty_scene("b"), 1).unwrap();
    fresh.register_serialized_resource::<Progression>("progression");
    assert_eq!(fresh.restore_serialized_resources(&snap.resources), 1);
    assert_eq!(
        fresh.resource::<Progression>(),
        Some(&Progression {
            coins: 42,
            level: 3
        })
    );
}
