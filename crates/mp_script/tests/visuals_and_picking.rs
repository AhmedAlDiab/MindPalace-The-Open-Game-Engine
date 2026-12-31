//! Behavioral tests for Luau `mp.set_border`, `mp.set_corner_radius`,
//! `mp.set_alpha`, `mp.pick`, and `mp.bounds`.

use mp_runtime::GameApp;
use mp_schema::{Canvas, Components, EntityDef, Scene, ShapeKind, ShapeSdf, Transform};
use mp_script::{ScriptConfig, ScriptVm, with_app_scope};

fn sample_scene() -> Scene {
    Scene {
        version: 1,
        name: "visuals-test".to_owned(),
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 200,
            height: 200,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: vec![EntityDef {
            id: Some(7),
            name: Some("box".to_owned()),
            components: Components {
                transform: Some(Transform {
                    x: 100.0,
                    y: 100.0,
                    rot: 0.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                }),
                shape_sdf: Some(ShapeSdf {
                    z_layer: 0.0,
                    shape: ShapeKind::RoundedRect,
                    size: [40.0, 20.0],
                    corner_radius: 0.0,
                    fill: [1.0, 1.0, 1.0, 1.0],
                    border: [0.0, 0.0, 0.0, 1.0],
                    border_width: 0.0,
                    shadow_feather: 0.0,
                    shadow_offset: [0.0, 0.0],
                    shadow_strength: 0.0,
                    clip_rect: None,
                }),
                ..Components::default()
            },
        }],
    }
}

#[test]
fn visuals_styling_and_picking_bridges_behave_deterministically() {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let mut app = GameApp::from_scene(sample_scene(), 1).expect("app");
    let chunk = r#"
        local id = mp.entity("box")
        assert(id == 7)
        assert(mp.set_alpha(id, 0.5))
        assert(mp.set_border(id, 1.0, 0.0, 0.0, 1.0, 2.0))
        assert(mp.set_corner_radius(id, 6.0))
        assert(mp.set_alpha(9999, 0.5) == false)
        assert(mp.set_border(9999, 1, 0, 0, 1, 1) == false)
        assert(mp.set_corner_radius(9999, 4.0) == false)
        local bx, by, bw, bh = mp.bounds(id)
        assert(bx ~= nil and by ~= nil and bw == 40 and bh == 20)
        assert(mp.pick(100, 100) == id)
        assert(mp.pick(0, 0) == nil)
    "#;
    with_app_scope(&mut app, || vm.eval_chunk("visuals.luau", chunk)).expect("eval");
}
