//! Mid-play state-preserving Luau hot-reload regression tests.

use mp_core::StableId;
use mp_runtime::GameApp;
use mp_schema::{Canvas, Components, EntityDef, Scene, Transform};
use mp_script::{ScriptConfig, ScriptPlugin, ScriptVm};

fn test_scene() -> Scene {
    Scene {
        version: 1,
        name: "hot-reload-test".to_owned(),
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
                transform: Some(Transform {
                    x: 10.0,
                    y: 20.0,
                    rot: 0.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                }),
                ..Components::default()
            },
        }],
    }
}

const SCRIPT_V1: &str = r#"--!strict
local M = {}

function M.on_init(state)
    state.score = 0
    state.player = mp.entity("player")
end

function M.on_tick(state, _dt)
    state.score += 1
    if state.player then
        local x, y = mp.pos(state.player)
        mp.set_pos(state.player, x + 2, y)
    end
end

return M
"#;

const SCRIPT_V2: &str = r#"--!strict
local M = {}

function M.on_init(state)
    -- Must NOT be re-run during hot reload.
    state.score = 9999
end

function M.on_tick(state, _dt)
    state.score += 10
    if state.player then
        local x, y = mp.pos(state.player)
        mp.set_pos(state.player, x + 50, y)
    end
end

return M
"#;

#[test]
fn hot_reload_preserves_state_and_entities_while_swapping_tick_logic() {
    let plugin = ScriptPlugin::from_source("game.luau", SCRIPT_V1, ScriptConfig::default());
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(5);
    let mid = app.snapshot();
    assert_eq!(mid.script_state.as_ref().unwrap()["score"], 5);
    let x_before = {
        let entity = app.world().entity(StableId(1)).expect("player");
        app.world().world().get::<&Transform>(entity).expect("tr").x
    };
    assert_eq!(x_before, 20.0);

    app.reload_script("game.luau", SCRIPT_V2)
        .expect("valid reload");
    app.run_ticks(2);
    let after = app.snapshot();
    assert_eq!(
        after.script_state.as_ref().unwrap()["score"],
        25,
        "state.score must continue from 5 (+10 * 2), never re-running on_init"
    );
    let x_after = {
        let entity = app.world().entity(StableId(1)).expect("player");
        app.world().world().get::<&Transform>(entity).expect("tr").x
    };
    assert_eq!(x_after, 120.0, "position must continue from 20 (+50 * 2)");
}

#[test]
fn broken_hot_reload_preserves_previous_callbacks_and_returns_diagnostic() {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let diag = vm
        .hot_reload(
            "broken.luau",
            "--!strict\nlocal M = {}\nfunction (\nreturn M\n",
        )
        .err()
        .expect("syntax error must fail reload");
    assert_eq!(diag.file, "broken.luau");
    assert!(diag.line >= 3, "expected line >= 3, got {}", diag.line);
    assert_eq!(diag.code, "MP_SCRIPT_SYNTAX");

    let plugin = ScriptPlugin::from_source("game.luau", SCRIPT_V1, ScriptConfig::default());
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(3);
    assert!(
        app.reload_script("game.luau", "local bad = math.random()\nreturn {}\n")
            .is_err()
    );
    assert!(
        app.reload_script("game.luau", "--!strict\nerror('boom at load')\n")
            .is_err()
    );
    app.run_ticks(2);
    let snap = app.snapshot();
    assert_eq!(
        snap.script_state.as_ref().unwrap()["score"],
        5,
        "old working on_tick must continue after rejected reloads"
    );
}

#[test]
fn plugin_registration_reports_initialization_errors_without_panicking() {
    let plugin = ScriptPlugin::from_source(
        "bad-init.luau",
        "--!strict\nerror('initial load failed')\nreturn {}",
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app builds");
    app.run_ticks(1);
    assert!(app.snapshot().script_state.is_none());
    assert!(
        app.script_error()
            .expect("script error")
            .contains("bad-init.luau")
    );
}

#[test]
fn non_function_callbacks_are_rejected_during_initial_load_and_reload() {
    let bad_plugin = ScriptPlugin::from_source(
        "initial.luau",
        "return { on_tick = 1 }",
        ScriptConfig::default(),
    );
    let mut rejected = GameApp::from_scene_with_plugin(test_scene(), 42, &bad_plugin)
        .expect("registration captures invalid callback error");
    rejected.run_ticks(1);
    assert!(rejected.snapshot().script_state.is_none());
    assert!(
        rejected
            .script_error()
            .expect("callback error")
            .contains("on_tick")
    );

    let plugin = ScriptPlugin::from_source("game.luau", SCRIPT_V1, ScriptConfig::default());
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(2);
    assert!(
        app.reload_script("game.luau", "return { on_tick = false }")
            .is_err()
    );
    app.run_ticks(1);
    assert_eq!(app.snapshot().script_state.as_ref().unwrap()["score"], 3);
}

#[test]
fn on_reload_migrates_state_and_failed_migration_keeps_old_state_and_callbacks() {
    let plugin = ScriptPlugin::from_source("game.luau", SCRIPT_V1, ScriptConfig::default());
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(3);
    let migrated = r#"--!strict
local M = {}
function M.on_reload(state) state.score += 100 end
function M.on_tick(state, _dt) state.score += 10 end
return M
"#;
    app.reload_script("game.luau", migrated).expect("migration");
    app.run_ticks(1);
    assert_eq!(app.snapshot().script_state.as_ref().unwrap()["score"], 113);

    let failing = r#"--!strict
local M = {}
function M.on_reload(state) state.score = -1 error('migration failed') end
function M.on_tick(state, _dt) state.score += 1000 end
return M
"#;
    assert!(app.reload_script("game.luau", failing).is_err());
    app.run_ticks(1);
    assert_eq!(app.snapshot().script_state.as_ref().unwrap()["score"], 123);
}

#[test]
fn watchdog_error_recovers_after_reload_without_rerunning_on_init() {
    let config = ScriptConfig {
        instruction_limit_per_tick: 5_000,
        ..ScriptConfig::default()
    };
    let plugin = ScriptPlugin::from_source(
        "spin.luau",
        "--!strict\nlocal M = {}\nfunction M.on_init(state) state.score = 1 end\nfunction M.on_tick(state) while true do end end\nreturn M\n",
        config,
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(1);
    assert!(app.snapshot().script_state.is_none());
    assert!(
        app.script_error()
            .expect("watchdog error")
            .contains("instruction")
    );
    let fixed = "--!strict\nlocal M = {}\nfunction M.on_init(state) state.score = 999 end\nfunction M.on_tick(state) state.score += 10 end\nreturn M\n";
    app.reload_script("spin.luau", fixed)
        .expect("reload after watchdog");
    app.run_ticks(1);
    let state = app.snapshot().script_state.expect("recovered state");
    assert_eq!(state["score"], 11);
    assert!(app.script_error().is_none());
}

#[test]
fn reload_clones_cyclic_aliased_tables_and_discards_failed_migration_mutations() {
    let initial = r#"--!strict
local M = {}
function M.on_init(state)
    local shared = { value = 0, parent = state }
    local key = { owner = state }
    state.self = state
    state.first = shared
    state.second = shared
    state.lookup_key = key
    state[key] = shared
end
return M
"#;
    let plugin = ScriptPlugin::from_source("graph.luau", initial, ScriptConfig::default());
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(1);

    let failed = r#"--!strict
local M = {}
function M.on_reload(state)
    state.first.value = 99
    error('reject migration')
end
return M
"#;
    assert!(app.reload_script("graph.luau", failed).is_err());

    let successful = r#"--!strict
local M = {}
function M.on_reload(state)
    assert(state.self == state)
    assert(state.first == state.second)
    assert(state.first.parent == state)
    assert(state[state.lookup_key] == state.first)
    assert(state.lookup_key.owner == state)
    assert(state.first.value == 0)
    state.first.value = 1
end
function M.on_tick(state, _dt)
    mp.storage_set("migrated_value", tostring(state.first.value))
    mp.storage_set("aliased", tostring(state.first == state.second))
end
return M
"#;
    app.reload_script("graph.luau", successful)
        .expect("cycle-safe migration with cloned table keys");
    app.run_ticks(1);
    assert_eq!(
        app.storage().get("script.migrated_value"),
        Some(b"1".as_slice())
    );
    assert_eq!(
        app.storage().get("script.aliased"),
        Some(b"true".as_slice())
    );
}
