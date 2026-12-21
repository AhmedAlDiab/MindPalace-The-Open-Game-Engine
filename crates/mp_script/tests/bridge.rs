//! Integration tests for the flat `StableId` `mp.*` Luau handle bridge.

use mp_core::StableId;
use mp_platform::HapticPrimitive;
use mp_runtime::{GameApp, HapticRequest};
use mp_schema::{Canvas, Components, EntityDef, Scene, ShapeKind, ShapeSdf, Transform};
use mp_script::{ScriptConfig, ScriptVm, with_app_scope};

fn test_scene() -> Scene {
    Scene {
        version: 1,
        name: "bridge-test".to_owned(),
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 1080,
            height: 2400,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: vec![EntityDef {
            id: Some(7),
            name: Some("player".to_owned()),
            components: Components {
                transform: Some(Transform {
                    x: 10.0,
                    y: 20.0,
                    rot: 0.25,
                    scale_x: 1.0,
                    scale_y: 2.0,
                }),
                shape_sdf: Some(ShapeSdf {
                    z_layer: 0.0,
                    shape: ShapeKind::Circle,
                    size: [64.0, 64.0],
                    corner_radius: 0.0,
                    fill: [1.0, 0.5, 0.25, 1.0],
                    border: [1.0, 1.0, 1.0, 1.0],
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
fn bridge_roundtrips_transforms_visibility_ui_haptics_and_sfx() {
    let mut app = GameApp::from_scene(test_scene(), 42).expect("app");
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");

    let script = r#"--!strict
local id = mp.entity("player")
assert(id == 7, "expected stable id 7")
local x, y = mp.pos(id)
assert(x == 10 and y == 20)
assert(mp.set_pos(id, 123, 456))
local nx, ny = mp.pos(id)
assert(nx == 123 and ny == 456)

assert(mp.set_scale(id, 3, 4))
local sx, sy = mp.scale(id)
assert(sx == 3 and sy == 4)

assert(mp.set_rot(id, 1.5))
assert(mp.rot(id) == 1.5)

assert(mp.visible(id) == true)
assert(mp.set_visible(id, false))
assert(mp.visible(id) == false)

assert(mp.ui_text("score", "99"))
assert(mp.ui_visible("hud", false))
assert(mp.haptic("thud"))
assert(not mp.haptic("unknown_kind"))
assert(not mp.play_sfx(0, 1.0)) -- no audio handle in headless test
assert(mp.rng() >= 0 and mp.rng() < 1)
assert(mp.tick() == 0)
return true
"#;

    let res = with_app_scope(&mut app, || vm.eval_chunk("bridge.luau", script));
    assert!(res.is_ok(), "bridge script failed: {res:?}");

    let entity = app.world().entity(StableId(7)).expect("player entity");
    let tr = app.world().world().get::<&Transform>(entity).expect("tr");
    assert_eq!(tr.x, 123.0);
    assert_eq!(tr.y, 456.0);
    assert_eq!(tr.scale_x, 3.0);
    assert_eq!(tr.scale_y, 4.0);
    assert_eq!(tr.rot, 1.5);

    let shape = app.world().world().get::<&ShapeSdf>(entity).expect("shape");
    assert_eq!(shape.fill[3], 0.0);
    drop(shape);
    drop(tr);

    assert_eq!(app.ui_mutations().len(), 2);
    let haptics: Vec<_> = app.take_haptics().collect();
    assert_eq!(haptics.len(), 1);
    assert_eq!(
        haptics[0],
        HapticRequest::Primitive {
            primitive: HapticPrimitive::Thud,
            intensity: 1.0,
        }
    );
}

#[test]
fn bridge_rejects_nan_inf_and_invalid_handles() {
    let mut app = GameApp::from_scene(test_scene(), 42).expect("app");
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");

    let script = r#"--!strict
local id = mp.entity("player")
local nan = 0 / 0
local inf = 1 / 0
assert(not mp.set_pos(id, nan, 1))
assert(not mp.set_pos(id, 1, inf))
assert(not mp.set_scale(id, -inf, 1))
assert(not mp.set_rot(id, nan))
assert(not mp.play_sfx(0, nan))

assert(mp.entity("missing") == nil)
assert(mp.pos(9999) == nil)
assert(mp.scale(9999) == nil)
assert(mp.rot(9999) == nil)
assert(mp.visible(9999) == nil)
assert(not mp.set_pos(9999, 1, 2))
assert(not mp.set_visible(9999, true))
assert(not mp.despawn(9999))
return true
"#;

    let res = with_app_scope(&mut app, || vm.eval_chunk("safety.luau", script));
    assert!(res.is_ok(), "safety script failed: {res:?}");

    let entity = app.world().entity(StableId(7)).expect("player entity");
    let tr = app.world().world().get::<&Transform>(entity).expect("tr");
    assert_eq!(tr.x, 10.0);
    assert_eq!(tr.y, 20.0);
    assert_eq!(tr.scale_x, 1.0);
    assert_eq!(tr.scale_y, 2.0);
    assert_eq!(tr.rot, 0.25);
    drop(tr);

    let despawn = with_app_scope(&mut app, || {
        vm.eval_chunk("despawn.luau", "return mp.despawn(7) and not mp.pos(7)")
    });
    assert!(despawn.is_ok(), "despawn failed: {despawn:?}");
    assert!(app.world().entity(StableId(7)).is_none());
}
