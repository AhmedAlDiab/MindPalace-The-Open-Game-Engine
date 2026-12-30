use super::*;
use mp_schema::{
    Canvas, Components, EntityDef, SCENE_VERSION, Scene, ShapeKind, ShapeSdf, Visible,
};

fn scene_with_entities(entities: Vec<EntityDef>) -> GameApp {
    let scene = Scene {
        version: SCENE_VERSION,
        name: "hit_test".into(),
        demo_motion: false,
        canvas: Canvas {
            width: 320,
            height: 240,
            background: [0.0; 4],
        },
        root_entities: entities,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    };
    GameApp::from_scene(scene, 7).expect("app builds")
}

fn shape_entity(id: u64, x: f32, y: f32, z: f32, shape: ShapeKind, size: [f32; 2]) -> EntityDef {
    EntityDef {
        id: Some(id),
        name: None,
        components: Components {
            transform: Some(Transform {
                x,
                y,
                ..Transform::default()
            }),
            shape_sdf: Some(ShapeSdf {
                shape,
                size,
                z_layer: z,
                ..ShapeSdf::default()
            }),
            ..Components::default()
        },
    }
}

#[test]
fn hit_test_sorts_front_to_back_skips_hidden_and_respects_screen_space() {
    let mut hidden = shape_entity(
        3,
        160.0,
        120.0,
        99.0,
        ShapeKind::RoundedRect,
        [100.0, 100.0],
    );
    hidden.components.visible = Some(Visible(false));

    let mut hud = shape_entity(4, 20.0, 20.0, 10.0, ShapeKind::RoundedRect, [40.0, 40.0]);
    hud.components.screen_space = Some(ScreenSpace {});

    let mut app = scene_with_entities(vec![
        shape_entity(1, 160.0, 120.0, 1.0, ShapeKind::RoundedRect, [80.0, 80.0]),
        shape_entity(2, 160.0, 120.0, 5.0, ShapeKind::Circle, [60.0, 60.0]),
        hidden,
        hud,
    ]);

    let mut out = [StableId(0); 8];
    let n = app.hit_test_entities_into(160.0, 120.0, &mut out);
    assert_eq!(n, 2);
    assert_eq!(&out[..n], &[StableId(2), StableId(1)]);

    // Corner inside rect (80x80 => +/-40) but outside circle (radius 30 => sqrt(35^2+35^2) > 30).
    let corner_n = app.hit_test_entities_into(195.0, 155.0, &mut out);
    assert_eq!(corner_n, 1);
    assert_eq!(out[0], StableId(1));

    // Pan camera: world entities move, ScreenSpace HUD stays pinned at (20, 20).
    app.camera_rig_mut().set_position([500.0, 500.0]);
    let hud_n = app.hit_test_entities_into(20.0, 20.0, &mut out);
    assert_eq!(hud_n, 1);
    assert_eq!(out[0], StableId(4));
}
