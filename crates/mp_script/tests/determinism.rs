//! Determinism, `state_hash`, `state_diff`, and lifecycle tests for `ScriptPlugin`.

use mp_core::StableId;
use mp_runtime::{GameApp, TouchEvent, TouchPhase, WidgetEvent, state_diff::diff_state_json};
use mp_schema::{Canvas, Components, EntityDef, Scene, Transform};
use mp_script::state_sync::lua_value_to_canonical_json;
use mp_script::{ScriptConfig, ScriptError, ScriptPlugin, ScriptVm};

fn test_scene() -> Scene {
    Scene {
        version: 1,
        name: "det-test".to_owned(),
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
            id: Some(1),
            name: Some("player".to_owned()),
            components: Components {
                transform: Some(Transform::default()),
                ..Components::default()
            },
        }],
    }
}

const SCRIPT: &str = r#"--!strict
local M = {}

function M.on_init(state)
    state.score = 0
    state.gestures = 0
    state.clicks = 0
    state.player = mp.entity("player")
end

function M.on_gesture(state, kind, x, y, dx, dy)
    if kind == "tap" then
        state.gestures += 1
    end
end

function M.on_ui(state, widget, kind)
    if kind == "click" then
        state.clicks += 1
    end
end

function M.on_tick(state, dt)
    state.score += 1
    if state.player then
        local x, y = mp.pos(state.player)
        mp.set_pos(state.player, x + mp.cos(state.score * 0.1) * dt * 60, y + 1)
    end
end

return M
"#;

#[test]
fn two_independent_runs_produce_identical_state_hash() {
    let plugin = ScriptPlugin::from_source("game.luau", SCRIPT, ScriptConfig::default());
    let mut a = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app a");
    let mut b = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app b");
    a.run_ticks(300);
    b.run_ticks(300);
    let snap_a = a.snapshot();
    let snap_b = b.snapshot();
    assert_eq!(snap_a.state_hash, snap_b.state_hash);
    assert_eq!(snap_a.script_state.as_ref().unwrap()["score"], 300);
}

#[test]
fn script_state_mutation_changes_hash_and_appears_in_diff() {
    let plugin = ScriptPlugin::from_source("game.luau", SCRIPT, ScriptConfig::default());
    let mut a = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app a");
    let mut b = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app b");
    a.run_ticks(5);
    b.run_ticks(5);
    b.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 100.0,
        y: 100.0,
        phase: TouchPhase::Down,
        timestamp_us: 100_000,
    });
    b.step();
    b.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 100.0,
        y: 100.0,
        phase: TouchPhase::Up,
        timestamp_us: 120_000,
    });
    b.ui_events_mut().push(WidgetEvent::Click { widget: 3 });
    b.step();
    a.run_ticks(2);

    let sa = a.snapshot();
    let sb = b.snapshot();
    assert_ne!(sa.state_hash, sb.state_hash);
    assert_eq!(sb.script_state.as_ref().unwrap()["gestures"], 1);
    assert_eq!(sb.script_state.as_ref().unwrap()["clicks"], 1);

    let diff = diff_state_json(&a.canonical_state_string(), &b.canonical_state_string(), 16)
        .expect("diff");
    assert!(!diff.is_empty());
    assert!(
        diff.first
            .iter()
            .any(|e| e.path.starts_with("/script_state"))
    );
    assert!(a.world().entity(StableId(1)).is_some());
}

#[test]
fn canonical_json_tags_non_finite_and_rejects_cycles_and_functions() {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let vals = vm
        .eval_chunk(
            "nf.luau",
            "return { a = 0 / 0, b = 1 / 0, c = -1 / 0, d = -0.0, e = { 10, 20 } }",
        )
        .expect("eval");
    let json = lua_value_to_canonical_json(&vals).expect("json");
    assert_eq!(json["a"]["$non_finite"], "nan");
    assert_eq!(json["b"]["$non_finite"], "inf");
    assert_eq!(json["c"]["$non_finite"], "-inf");
    assert_eq!(json["d"], 0.0);
    assert_eq!(json["e"], serde_json::json!([10, 20]));

    let cyclic = vm
        .eval_chunk("cyc.luau", "local t = {} t.self = t return t")
        .expect("cyclic");
    assert!(matches!(
        lua_value_to_canonical_json(&cyclic),
        Err(ScriptError::Serialization(_))
    ));

    let func = vm
        .eval_chunk("fn.luau", "return { cb = function() end }")
        .expect("func");
    assert!(matches!(
        lua_value_to_canonical_json(&func),
        Err(ScriptError::Serialization(_))
    ));
}

#[test]
fn canonical_json_rejects_integer_string_key_collision_and_normalizes_integer_numbers() {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let collision = vm
        .eval_chunk(
            "collision.luau",
            "local t = {[1] = 'int', ['1'] = 'str'} return t",
        )
        .expect("eval");
    assert!(matches!(
        lua_value_to_canonical_json(&collision),
        Err(ScriptError::Serialization(message))
            if message.contains("colliding canonical table key: 1")
    ));

    let values = vm
        .eval_chunk("numbers.luau", "return {integer = 1, float = 1.0}")
        .expect("eval");
    let canonical = lua_value_to_canonical_json(&values).expect("canonical JSON");
    assert_eq!(canonical["integer"], canonical["float"]);

    let large_collision = vm
        .eval_chunk(
            "large-collision.luau",
            "return {[9223372036854775808] = 'int', ['9223372036854776000'] = 'str'}",
        )
        .expect("large collision eval");
    assert!(matches!(
        lua_value_to_canonical_json(&large_collision),
        Err(ScriptError::Serialization(message))
            if message.contains("colliding canonical table key: 9223372036854776000")
    ));
}

#[test]
fn failed_snapshot_serialization_keeps_last_good_state_and_reports_error_metadata() {
    let plugin = ScriptPlugin::from_source(
        "state-error.luau",
        "--!strict\nlocal M = {}\nfunction M.on_init(state) state.value = 12 end\nfunction M.on_tick(state) state.ticks = (state.ticks or 0) + 1; if state.ticks == 2 then state.bad = function() end end end\nreturn M",
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(1);
    let initial = app.snapshot();
    assert_eq!(initial.script_state.as_ref().unwrap()["value"], 12);

    app.run_ticks(1);
    let failed = app.snapshot();
    let state = failed.script_state.as_ref().unwrap();
    assert!(state["$script_state_error"].as_str().is_some());
    assert_eq!(state["$last_good"]["value"], 12);
}

#[test]
fn locked_600_tick_luau_state_hash_is_compiler_and_profile_invariant() {
    let source = r#"--!strict
local M = {}

function M.on_init(state)
    state.ticks = 0
    state.acc = 0.0
    state.player = mp.entity("player")
end

function M.on_tick(state, dt)
    state.ticks += 1
    state.acc += mp.rng() * 0.01 + dt
    local id = state.player
    if id then
        local x, y = mp.pos(id)
        local angle = state.ticks * 0.05
        mp.set_pos(id, x + mp.cos(angle) * 0.5, y + mp.sin(angle) * 0.5)
    end
end

return M
"#;
    let plugin = ScriptPlugin::from_source("locked.luau", source, ScriptConfig::default());
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(600);
    let actual = app.snapshot().state_hash;
    assert_eq!(
        actual, "a323325b725f8342",
        "locked 600-tick mp_script Luau state_hash diverged"
    );
}
