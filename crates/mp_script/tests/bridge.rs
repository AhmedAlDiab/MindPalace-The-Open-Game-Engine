//! Integration tests for the flat `StableId` `mp.*` Luau handle bridge.

use mp_core::StableId;
use mp_platform::HapticPrimitive;
use mp_runtime::{GameApp, HapticRequest};
use mp_schema::{Canvas, Components, EntityDef, Scene, ShapeKind, ShapeSdf, Transform};
use mp_script::{ScriptConfig, ScriptPlugin, ScriptVm, with_app_scope};

#[path = "bridge/contract.rs"]
mod contract;

fn test_scene() -> Scene {
    Scene {
        version: 1,
        name: "bridge-test".to_owned(),
        demo_motion: false,
        ui: Some(
            serde_json::from_value(serde_json::json!({
                "root": {
                    "type": "stack",
                    "children": [
                        {
                            "type": "stack",
                            "name": "hud",
                            "children": [
                                { "type": "text", "name": "score", "text": "0" }
                            ]
                        }
                    ]
                }
            }))
            .expect("ui fixture"),
        ),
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
        root_entities: vec![
            EntityDef {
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
            },
            EntityDef {
                id: Some(8),
                name: Some("no-visual".to_owned()),
                components: Components {
                    transform: Some(Transform {
                        x: 0.0,
                        y: 0.0,
                        rot: 0.0,
                        scale_x: 1.0,
                        scale_y: 1.0,
                    }),
                    ..Components::default()
                },
            },
        ],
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
    assert_eq!(shape.fill[3], 1.0);
    assert!(!app.is_visible(StableId(7)));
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
assert(mp.pos("bad") == nil)
assert(not mp.set_pos("bad", 1, 2))
assert(not mp.play_sfx("bad", 1))
assert(not mp.ui_text(1, "text"))
assert(not mp.ui_text("missing", "text"))

assert(mp.entity("missing") == nil)
assert(mp.pos(9999) == nil)
assert(mp.scale(9999) == nil)
assert(mp.rot(9999) == nil)
assert(mp.visible(9999) == nil)
assert(mp.visible(8) == true)
assert(mp.set_visible(8, false))
assert(mp.visible(8) == false)
assert(mp.set_visible(8, true))
assert(mp.visible(8) == true)
assert(mp.visible("bad") == nil)
assert(mp.visible(id) == true)
assert(mp.set_visible(id, false))
assert(mp.visible(id) == false)
assert(not mp.set_pos(9999, 1, 2))
assert(not mp.set_visible(9999, true))
assert(not mp.set_visible(9999, false))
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

#[test]
fn log_rings_are_vm_local_and_move_with_the_vm() {
    let vm_a = ScriptVm::new(ScriptConfig::default()).expect("vm a");
    let vm_b = ScriptVm::new(ScriptConfig::default()).expect("vm b");
    vm_a.eval_chunk("a.luau", "mp.log('a1')").unwrap();
    vm_b.eval_chunk("b.luau", "mp.log('b1')").unwrap();
    vm_a.eval_chunk("a.luau", "mp.log('a2')").unwrap();
    vm_b.eval_chunk("b.luau", "mp.log('b2')").unwrap();

    let mut bytes = [0; 4];
    let mut lengths = [0; 2];
    // Neither a short byte buffer nor a short lengths buffer consumes the tail.
    assert_eq!(vm_a.drain_logs(&mut bytes[..1], &mut lengths), 0);
    assert_eq!(vm_a.drain_logs(&mut bytes, &mut lengths[..1]), 1);
    assert_eq!(lengths[0], 2);
    assert_eq!(&bytes[..2], b"a1");

    std::thread::spawn(move || {
        // Pending logs and the callback's destination travel with their VM.
        vm_a.eval_chunk("a.luau", "mp.log('a3')").unwrap();
        assert_eq!(vm_a.drain_logs(&mut bytes, &mut lengths), 2);
        assert_eq!(lengths, [2, 2]);
        assert_eq!(&bytes, b"a2a3");
        assert_eq!(vm_a.drain_logs(&mut bytes, &mut lengths), 0);
        assert_eq!(vm_b.drain_logs(&mut bytes, &mut lengths), 2);
        assert_eq!(lengths, [2, 2]);
        assert_eq!(&bytes, b"b1b2");
        assert_eq!(vm_b.drain_logs(&mut bytes, &mut lengths), 0);
    })
    .join()
    .expect("VMs remain Send with isolated logs");
}

#[test]
fn runtime_hook_log_drains_do_not_consume_other_hooks_records() {
    let plugin_a = ScriptPlugin::from_source(
        "a.luau",
        "return { on_tick = function() mp.log('a') end }",
        ScriptConfig::default(),
    );
    let plugin_b = ScriptPlugin::from_source(
        "b.luau",
        "return { on_tick = function() mp.log('b') end }",
        ScriptConfig::default(),
    );
    let mut app_a = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin_a).unwrap();
    let mut app_b = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin_b).unwrap();
    app_a.run_ticks(1);
    app_b.run_ticks(1);
    app_a.run_ticks(1);

    let mut bytes = [0; 4];
    let mut lengths = [0; 4];
    assert_eq!(app_a.drain_runtime_hook_logs(&mut bytes, &mut lengths), 2);
    assert_eq!(&lengths[..2], &[1, 1]);
    assert_eq!(&bytes[..2], b"aa");
    assert_eq!(app_a.drain_runtime_hook_logs(&mut bytes, &mut lengths), 0);
    assert_eq!(app_b.drain_runtime_hook_logs(&mut bytes, &mut lengths), 1);
    assert_eq!(lengths[0], 1);
    assert_eq!(&bytes[..1], b"b");
    assert_eq!(app_b.drain_runtime_hook_logs(&mut bytes, &mut lengths), 0);
}

#[test]
fn set_visible_restores_authored_alpha_rgb_and_defaults() {
    let mut scene = test_scene();
    let mut faded = scene.root_entities[0].clone();
    faded.id = Some(9);
    faded.name = Some("faded".to_owned());
    faded.components.shape_sdf.as_mut().expect("shape").fill = [0.1, 0.2, 0.3, 0.0];
    scene.root_entities.push(faded);
    let mut app = GameApp::from_scene(scene, 42).expect("app");
    {
        let mut shape = app
            .world()
            .get::<&mut ShapeSdf>(StableId(7))
            .expect("shape");
        shape.fill[3] = 0.35;
    }
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let script = r#"--!strict
assert(mp.set_visible(7, false) and mp.visible(7) == false)
assert(mp.set_visible(7, false))
assert(mp.set_visible(7, true) and mp.visible(7) == true)
assert(mp.set_visible(7, true))
assert(mp.set_visible(9, true) and mp.visible(9) == true)
"#;
    with_app_scope(&mut app, || vm.eval_chunk("visibility.luau", script)).expect("visibility");
    let fill = |id: u64| {
        app.world()
            .world()
            .get::<&ShapeSdf>(app.entity(StableId(id)).expect("entity"))
            .expect("shape")
            .fill
    };
    assert_eq!(fill(7), [1.0, 0.5, 0.25, 0.35]);
    assert_eq!(fill(9), [0.1, 0.2, 0.3, 0.0]);
}

#[test]
fn set_visible_hides_border_only_shape_sdf() {
    let mut scene = test_scene();
    let shape = scene.root_entities[0]
        .components
        .shape_sdf
        .as_mut()
        .expect("shape");
    shape.fill = [0.0, 0.0, 0.0, 0.0];
    shape.border = [1.0, 1.0, 1.0, 1.0];
    shape.border_width = 4.0;
    let mut app = GameApp::from_scene(scene, 42).expect("app");
    let visible_quads = app.quads().len();
    assert!(visible_quads > 0);

    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let script = r#"--!strict
assert(mp.set_visible(7, false) and mp.visible(7) == false)
return true
"#;
    with_app_scope(&mut app, || vm.eval_chunk("border-hidden.luau", script)).expect("hide border");
    let hidden_quads = app.quads().len();
    assert!(hidden_quads < visible_quads);

    with_app_scope(&mut app, || {
        vm.eval_chunk("border-shown.luau", "assert(mp.set_visible(7, true))")
    })
    .expect("show border");
    assert!(app.quads().len() > hidden_quads);
}

#[test]
fn luau_keyboard_verbs_track_key_down_and_just_pressed() {
    let mut app = GameApp::from_scene(test_scene(), 42).expect("app");
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");

    let initial = with_app_scope(&mut app, || {
        vm.eval_chunk(
            "kbd0.luau",
            "return (not mp.key_down('KeyW')) and (not mp.key_just_pressed('Space'))",
        )
    })
    .expect("initial eval");
    assert_eq!(initial, mlua::Value::Boolean(true));

    app.on_key_down("KeyW");
    app.on_key_down("Space");
    let pressed = with_app_scope(&mut app, || {
        vm.eval_chunk(
            "kbd1.luau",
            "return mp.key_down('KeyW') and mp.key_just_pressed('Space') and (not mp.key_down(123))",
        )
    })
    .expect("pressed eval");
    assert_eq!(pressed, mlua::Value::Boolean(true));

    app.step();
    let held = with_app_scope(&mut app, || {
        vm.eval_chunk(
            "kbd2.luau",
            "return mp.key_down('KeyW') and (not mp.key_just_pressed('Space'))",
        )
    })
    .expect("held eval");
    assert_eq!(held, mlua::Value::Boolean(true));

    app.on_key_up("KeyW");
    let released = with_app_scope(&mut app, || {
        vm.eval_chunk("kbd3.luau", "return not mp.key_down('KeyW')")
    })
    .expect("released eval");
    assert_eq!(released, mlua::Value::Boolean(true));
}

#[test]
fn ui_text_logs_warning_only_when_label_exceeds_max_bytes() {
    let mut app = GameApp::from_scene(test_scene(), 42).expect("app");
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let mut bytes = [0u8; 256];
    let mut lens = [0usize; 8];

    with_app_scope(&mut app, || {
        vm.eval_chunk("short.luau", "mp.ui_text('score', string.rep('a', 96))")
    })
    .expect("short label");
    assert_eq!(vm.drain_logs(&mut bytes, &mut lens), 0);

    with_app_scope(&mut app, || {
        vm.eval_chunk("long.luau", "mp.ui_text('score', string.rep('a', 120))")
    })
    .expect("long label");
    let count = vm.drain_logs(&mut bytes, &mut lens);
    assert_eq!(count, 1);
    let msg = std::str::from_utf8(&bytes[..lens[0]]).unwrap();
    assert!(msg.contains("truncated"), "{msg}");
}
