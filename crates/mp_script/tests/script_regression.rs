//! Regression coverage for reload recovery and watchdog-safe migration.

use mp_runtime::GameApp;
use mp_schema::{Canvas, Scene};
use mp_script::{ScriptConfig, ScriptPlugin};

fn test_scene() -> Scene {
    Scene {
        version: 1,
        name: "script-regression".to_owned(),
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
        root_entities: Vec::new(),
    }
}

#[test]
fn failed_initial_load_recovers_after_reload_and_runs_on_init() {
    let bad = ScriptPlugin::from_source(
        "bad.luau",
        "--!strict\nerror('initial boom')\nreturn {}",
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &bad).expect("app");
    app.run_ticks(1);
    let initial = app.snapshot();
    let state = initial.script_state.as_ref().expect("error state");
    assert!(
        state["$script_error"]
            .as_str()
            .unwrap()
            .contains("initial boom")
    );
    assert!(state.get("$last_good").is_none());

    assert!(
        app.reload_script("bad.luau", "--!strict\nerror('still bad')\nreturn {}")
            .is_err()
    );
    let failed = app.snapshot();
    assert!(
        failed.script_state.as_ref().unwrap()["$script_error"]
            .as_str()
            .unwrap()
            .contains("still bad")
    );

    let good = r#"--!strict
local M = {}
function M.on_init(state) state.score = 7 end
function M.on_tick(state) state.score += 1 end
return M
"#;
    app.reload_script("", good).expect("reload failed hook");
    app.run_ticks(2);
    let state = app.snapshot().script_state.expect("live state");
    assert_eq!(state["score"], 9);
    assert!(state.get("$script_error").is_none());
}

#[test]
fn failed_on_init_reload_recovers_and_reruns_new_on_init() {
    let bad_init = ScriptPlugin::from_source(
        "init.luau",
        "--!strict\nlocal M = {}\nfunction M.on_init(state) error('init boom') end\nfunction M.on_tick(state) state.tick = true end\nreturn M\n",
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &bad_init).expect("app");
    app.run_ticks(1);
    let state = app.snapshot().script_state.expect("init error state");
    assert!(
        state["$script_error"]
            .as_str()
            .unwrap()
            .contains("init boom")
    );
    assert!(state["$last_good"].is_object());

    let good = r#"--!strict
local M = {}
function M.on_init(state) state.value = 42 end
function M.on_tick(state) state.value += 1 end
return M
"#;
    app.reload_script("init.luau", good)
        .expect("reload init failure");
    app.run_ticks(1);
    let state = app.snapshot().script_state.expect("recovered state");
    assert_eq!(state["value"], 43);
    assert!(state.get("$script_error").is_none());
}

#[test]
fn runtime_error_keeps_last_good_and_later_reload_skips_on_init() {
    let initial = ScriptPlugin::from_source(
        "states.luau",
        "--!strict\nlocal M = {}\nfunction M.on_init(state) state.score = 0 end\nfunction M.on_tick(state) state.score += 1 end\nreturn M\n",
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &initial).expect("app");
    app.run_ticks(3);
    assert_eq!(app.snapshot().script_state.as_ref().unwrap()["score"], 3);

    let failing = r#"--!strict
local M = {}
function M.on_init(state) state.score = 9999 end
function M.on_tick(state)
    state.score += 10
    if state.score >= 23 then error('runtime boom') end
end
return M
"#;
    app.reload_script("states.luau", failing)
        .expect("reload v2");
    app.run_ticks(1);
    assert_eq!(app.snapshot().script_state.as_ref().unwrap()["score"], 13);
    app.run_ticks(1);
    let errored = app.snapshot().script_state.expect("runtime error state");
    assert!(
        errored["$script_error"]
            .as_str()
            .unwrap()
            .contains("runtime boom")
    );
    assert_eq!(errored["$last_good"]["score"], 13);

    let recovered = r#"--!strict
local M = {}
function M.on_init(state) state.score = -100 end
function M.on_tick(state) state.score += 1 end
return M
"#;
    app.reload_script("states.luau", recovered)
        .expect("reload v3");
    app.run_ticks(1);
    let state = app.snapshot().script_state.expect("recovered state");
    assert_eq!(state["score"], 24);
    assert!(state.get("$script_error").is_none());
}

#[test]
fn failed_watchdog_migration_keeps_live_callback_and_next_call_resets() {
    let config = ScriptConfig {
        instruction_limit_per_tick: 5_000,
        ..ScriptConfig::default()
    };
    let initial = ScriptPlugin::from_source(
        "spin-migrate.luau",
        r#"--!strict
local M = {}
function M.on_init(state) state.score = 0 end
function M.on_tick(state) state.score += 1 end
return M
"#,
        config,
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &initial).expect("app");
    app.run_ticks(2);
    assert_eq!(app.snapshot().script_state.as_ref().unwrap()["score"], 2);

    let stuck = r#"--!strict
local M = {}
function M.on_reload(state)
    state.score = -1
    while true do end
end
function M.on_tick(state) state.score = -100 end
return M
"#;
    assert!(app.reload_script("spin-migrate.luau", stuck).is_err());
    app.run_ticks(1);
    let state = app.snapshot().script_state.expect("live state");
    assert_eq!(state["score"], 3);
    assert!(state.get("$script_error").is_none());
}
