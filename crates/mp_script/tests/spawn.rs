//! Scoped Luau prefab spawning and destructive handle validation.

use mp_core::StableId;
use mp_runtime::GameApp;
use mp_schema::validate_scene;
use mp_script::{ScriptConfig, ScriptVm, with_app_scope};

fn spawn_app() -> GameApp {
    let mut scene = validate_scene(
        "spawn.json",
        r#"{
            "name":"spawn", "canvas":{"width":320,"height":480},
            "root_entities":[{"id":0,"name":"zero"},{"id":7,"name":"player"}],
            "prefabs":{
                "orb":{"components":{
                    "Transform":{"x":20,"y":30,"rot":0.25,"scale_x":2,"scale_y":3},
                    "ShapeSdf":{"shape":"circle","size":[8,8]}
                }},
                "7":{"components":{}},
                "camera":{"components":{"Camera2D":{}}}
            }
        }"#,
    )
    .unwrap();
    // Inject a malformed typed prefab after scene validation so the runtime
    // still rejects it independently of the scene validator.
    let broken: mp_schema::PrefabDef = serde_json::from_value(serde_json::json!({
        "components":{"ShapeSdf":{"shape":"circle","size":[0,8]}}
    }))
    .unwrap();
    scene.prefabs.insert("broken".into(), broken);
    GameApp::from_scene(scene, 42).unwrap()
}

#[test]
fn spawn_sequence_is_deterministic_and_despawn_does_not_recycle_ids() {
    let run = || {
        let mut app = spawn_app();
        let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
        let script = r#"--!strict
local a = mp.spawn('orb', -4.5, 8)
assert(a == 8 and mp.entity('orb') == nil)
local x, y = mp.pos(a)
local sx, sy = mp.scale(a)
assert(x == -4.5 and y == 8 and sx == 2 and sy == 3 and mp.rot(a) == 0.25)
assert(mp.set_visible(a, false) and mp.set_rot(a, 0.75))
local b = mp.spawn('orb', 1, 2)
assert(b == 9 and mp.visible(b) and mp.rot(b) == 0.25)
assert(mp.despawn(a) and not mp.despawn(a))
assert(mp.pos(a) == nil and not mp.set_pos(a, 10, 20))
local c = mp.spawn('orb', 3, 4)
assert(c == 10 and not mp.despawn(a) and mp.pos(c) == 3)
assert(mp.despawn(0) and mp.entity('zero') == nil)
"#;
        with_app_scope(&mut app, || vm.eval_chunk("sequence.luau", script)).unwrap();
        assert_eq!(app.world().len(), 3);
        app.snapshot().state_hash
    };
    assert_eq!(run(), run());
}

#[test]
fn invalid_spawns_and_destructive_handles_never_coerce_or_mutate() {
    let mut app = spawn_app();
    let before = app.snapshot().state_hash;
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    let script = r#"--!strict
assert(mp.spawn() == nil and mp.spawn('orb', 1) == nil)
assert(mp.spawn('missing', 0, 0) == nil and mp.spawn('camera', 0, 0) == nil)
assert(mp.spawn('broken', 0, 0) == nil and mp.spawn(7, 1, 2) == nil)
assert(mp.spawn(string.char(255), 0, 0) == nil)
assert(mp.spawn('orb', '1', 2) == nil and mp.spawn('orb', 1, false) == nil)
assert(mp.spawn('orb', 0/0, 1) == nil and mp.spawn('orb', 1, 1/0) == nil)
assert(mp.spawn('orb', -1e100, 1) == nil and mp.spawn('orb', 1, 1e100) == nil)
assert(mp.despawn('7') == false and mp.despawn(7.25) == false)
assert(mp.despawn(-0.5) == false and mp.despawn(-1) == false)
assert(mp.despawn(0/0) == false and mp.despawn(1/0) == false)
assert(mp.despawn({}) == false and mp.despawn(8) == false)
assert(mp.entity('zero') == 0 and mp.entity('player') == 7)
"#;
    with_app_scope(&mut app, || vm.eval_chunk("invalid.luau", script)).unwrap();
    assert_eq!(app.snapshot().state_hash, before);
    assert_eq!(app.spawn().0, StableId(8));
}

#[test]
fn last_exact_id_round_trips_and_larger_live_ids_are_protected() {
    let mut app = spawn_app();
    let limit = GameApp::MAX_EXACT_SCRIPT_ID;
    app.world_mut().reserve_through(StableId(limit - 1));
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    let script = r#"--!strict
local last = mp.spawn('orb', 1, 2)
assert(last == 9007199254740991 and mp.despawn(last))
assert(mp.spawn('orb', 1, 2) == nil and mp.spawn('orb', 3, 4) == nil)
"#;
    with_app_scope(&mut app, || vm.eval_chunk("limit.luau", script)).unwrap();
    assert_eq!(app.world().len(), 2);
    let (unsafe_id, _) = app.spawn();
    assert_eq!(unsafe_id, StableId(limit + 1));
    with_app_scope(&mut app, || {
        vm.eval_chunk(
            "unsafe.luau",
            "assert(mp.despawn(9007199254740992) == false)",
        )
    })
    .unwrap();
    assert!(app.entity(unsafe_id).is_some());
}
