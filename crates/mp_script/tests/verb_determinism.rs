//! Compare independent live-plugin runs without changing the locked hash fixtures.

use mp_core::StableId;
use mp_runtime::GameApp;
use mp_schema::{ShapeSdf, Tilemap, Transform};
use mp_script::{ScriptConfig, ScriptPlugin};

const SCENE: &str = r#"{
    "name":"verbs", "canvas":{"width":128,"height":128},
    "root_entities":[{"id":1,"components":{"Transform":{},"Tilemap":{
        "tile_size":[1,1],"legend":{"W":{"solid":true,"color":[1,1,1,1]}},"rows":[" "]
    }}}],
    "prefabs":{"orb":{"components":{
        "Transform":{},"ShapeSdf":{"shape":"circle","size":[8,8]}
    }}}
}"#;

const SCRIPT: &str = r#"--!strict
return { on_tick = function(state, dt)
    local n = (state.done or 0) + 1
    if state.orb then assert(mp.despawn(state.orb)) end
    local id = assert(mp.spawn('orb', 0, 0))
    local x = mp.rng_range(1, 1000)
    local wall = (n % 2 == 1) == (mp.storage_get('mode') == 'normal')
    local tile = wall and 87 or 32
    assert(mp.tile_set(1, 0, 0, tile))
    assert(mp.tile_get(1, 0, 0) == tile)
    assert(mp.set_tint(id, wall and 1 or 0, 0, 0.5, 1))
    assert(mp.tween_pos(id, 100, 100, 1))
    assert(mp.stop_tween(id))
    assert(mp.tween_pos(id, x, tile, 0))
    assert(mp.camera_follow(id))
    assert(mp.camera_set_zoom(wall and 1.5 or 1))
    assert(mp.storage_set('last', wall and 'wall' or 'empty'))
    state.last = mp.storage_get('last')
    state.orb, state.x, state.done = id, x, n
end }
"#;

fn run(seed: u64, normal: bool) -> (Vec<String>, Vec<i32>) {
    let plugin = ScriptPlugin::from_source("verbs.luau", SCRIPT, ScriptConfig::default());
    let scene = serde_json::from_str(SCENE).unwrap();
    let mut app = GameApp::from_scene_with_plugin(scene, seed, &plugin).unwrap();
    let mode = if normal { "normal" } else { "reverse" };
    app.storage_mut()
        .set("script.mode", mode.as_bytes())
        .unwrap();
    let mut hashes = Vec::new();
    let mut positions = Vec::new();
    for n in 1..=60 {
        app.step();
        let snapshot = app.snapshot();
        let state = snapshot.script_state.expect("live plugin state");
        assert!(state.get("$script_error").is_none(), "{state}");
        assert!(state.get("$script_state_error").is_none(), "{state}");
        assert_eq!(state["done"], n, "{state}");
        let wall = (n % 2 == 1) == normal;
        assert_eq!(state["last"], if wall { "wall" } else { "empty" });
        let map = app.world().get::<&Tilemap>(StableId(1)).unwrap();
        assert_eq!(map.rows[0], if wall { "W" } else { " " });
        assert_eq!(app.tilemap_is_solid(StableId(1), [0.5, 0.5]), wall);
        let view = app.camera_rig().unshaken_view([128., 128.]);
        assert_eq!(view.zoom, if wall { 1.5 } else { 1. });
        assert_eq!(app.world().len(), 2);
        let id = StableId(state["orb"].as_u64().unwrap());
        let shape = app.world().get::<&ShapeSdf>(id).unwrap();
        assert_eq!(shape.fill, [if wall { 1. } else { 0. }, 0., 0.5, 1.]);
        let tr = app.world().get::<&Transform>(id).unwrap();
        assert_eq!(tr.y, if wall { 87. } else { 32. });
        assert!((1.0..=1000.0).contains(&tr.x));
        assert_eq!(state["x"], tr.x as i32);
        positions.push(tr.x as i32);
        hashes.push(snapshot.state_hash);
    }
    (hashes, positions)
}

#[test]
fn seeded_verbs_replay_and_respond_to_input_changes() {
    let baseline = run(42, true);
    assert_eq!(baseline, run(42, true));
    let reversed = run(42, false);
    assert_eq!(baseline.1, reversed.1);
    assert_ne!(baseline.0, reversed.0);
    let reseeded = run(43, true);
    assert_ne!(baseline.1, reseeded.1);
    assert_ne!(baseline.0, reseeded.0);
}
