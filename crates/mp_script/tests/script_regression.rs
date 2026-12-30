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
    assert!(initial.script_state.is_none());
    assert!(app.script_error().unwrap().contains("initial boom"));

    assert!(
        app.reload_script("bad.luau", "--!strict\nerror('still bad')\nreturn {}")
            .is_err()
    );
    let failed = app.snapshot();
    assert!(failed.script_state.is_none());
    assert!(app.script_error().unwrap().contains("still bad"));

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
    assert!(app.snapshot().script_state.is_none());
    assert!(app.script_error().unwrap().contains("init boom"));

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
    let errored = app.snapshot().script_state.expect("last good state");
    assert!(app.script_error().unwrap().contains("runtime boom"));
    assert_eq!(errored["score"], 13);
    assert!(errored.get("$script_error").is_none());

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

#[test]
fn check_then_load_and_tick_errors_surface_through_script_error() {
    let load_err_src = "--!strict\nerror(\"forced_web_error\")\n";
    assert!(
        mp_script::check_script_source("scripts/main.luau", load_err_src).is_empty(),
        "valid Luau error() script should pass Stage 1 check"
    );
    let load_plugin =
        ScriptPlugin::from_source("scripts/main.luau", load_err_src, ScriptConfig::default());
    let load_app =
        GameApp::from_scene_with_plugin(test_scene(), 42, &load_plugin).expect("load app");
    assert!(
        load_app
            .script_error()
            .is_some_and(|err| err.contains("forced_web_error")),
        "expected forced_web_error, got {:?}",
        load_app.script_error()
    );

    let tick_err_src = "--!strict\nlocal M = {}\nfunction M.on_tick(_s: any, _dt: number)\n    error(\"forced_tick_error\")\nend\nreturn M\n";
    assert!(
        mp_script::check_script_source("scripts/main.luau", tick_err_src).is_empty(),
        "valid Luau tick error script should pass Stage 1 check"
    );
    let tick_plugin =
        ScriptPlugin::from_source("scripts/main.luau", tick_err_src, ScriptConfig::default());
    let mut tick_app =
        GameApp::from_scene_with_plugin(test_scene(), 42, &tick_plugin).expect("tick app");
    assert!(tick_app.script_error().is_none());
    tick_app.step();
    assert!(
        tick_app
            .script_error()
            .is_some_and(|err| err.contains("forced_tick_error")),
        "expected forced_tick_error after step, got {:?}",
        tick_app.script_error()
    );

    let syntax_err_src = "--!strict\nlocal x = (\n";
    let diags = mp_script::check_script_source("scripts/main.luau", syntax_err_src);
    assert!(
        diags.iter().any(|d| d.code == "MP_SCRIPT_SYNTAX"),
        "expected MP_SCRIPT_SYNTAX diagnostic, got {diags:?}"
    );
}

#[test]
fn tick_one_error_without_prior_snapshot_returns_none_and_reloads() {
    let failing = ScriptPlugin::from_source(
        "first_tick_err.luau",
        "--!strict\nlocal M = {}\nfunction M.on_tick(state, _dt)\n    state.partial = 1\n    error('tick one boom')\nend\nreturn M\n",
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &failing).expect("app");
    app.run_ticks(1);
    assert!(app.script_error().unwrap().contains("tick one boom"));
    assert!(
        app.snapshot().script_state.is_none(),
        "snapshot_state must return None rather than a $script_error marker"
    );

    let recovered = "--!strict\nlocal M = {}\nfunction M.on_tick(state, _dt)\n    state.ok = true\nend\nreturn M\n";
    app.reload_script("first_tick_err.luau", recovered)
        .expect("reloading a loaded hook must succeed without unreachable!()");
    app.run_ticks(1);
    let state = app.snapshot().script_state.expect("recovered state");
    assert_eq!(state["ok"], true);
    assert!(state.get("$script_error").is_none());
}

#[test]
fn transient_tick_error_recovers_cleanly_on_next_tick() {
    let plugin = ScriptPlugin::from_source(
        "transient.luau",
        r#"--!strict
local M = {}
function M.on_init(state) state.count = 0 end
function M.on_tick(state, _dt)
    state.count += 1
    if state.count == 2 then error('transient boom') end
end
return M
"#,
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(1);
    assert_eq!(app.snapshot().script_state.unwrap()["count"], 1);
    assert!(app.script_error().is_none());

    app.run_ticks(1);
    assert!(app.script_error().unwrap().contains("transient boom"));
    assert_eq!(app.snapshot().script_state.unwrap()["count"], 1);

    app.run_ticks(1);
    assert!(!app.last_tick_script_had_error());
    assert!(app.script_error().is_some());
    assert_eq!(app.snapshot().script_state.unwrap()["count"], 1);
}

#[test]
fn gesture_error_aborts_same_tick_and_recovers_next_tick() {
    use mp_runtime::{TouchEvent, TouchPhase};

    let plugin = ScriptPlugin::from_source(
        "gesture_err.luau",
        r#"--!strict
local M = {}
function M.on_init(state) state.ticks = 0 end
function M.on_gesture(_state, _kind, _x, _y, _dx, _dy)
    error('gesture boom')
end
function M.on_tick(state, _dt)
    state.ticks += 1
end
return M
"#,
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(1);
    assert_eq!(app.snapshot().script_state.unwrap()["ticks"], 1);

    app.push_touch_event(TouchEvent {
        pointer_id: 1,
        x: 10.0,
        y: 10.0,
        phase: TouchPhase::Down,
        timestamp_us: 1000,
    });
    app.push_touch_event(TouchEvent {
        pointer_id: 1,
        x: 10.0,
        y: 10.0,
        phase: TouchPhase::Up,
        timestamp_us: 2000,
    });
    app.run_ticks(1);
    assert!(app.script_error().unwrap().contains("gesture boom"));
    assert_eq!(app.snapshot().script_state.unwrap()["ticks"], 1);

    app.run_ticks(1);
    assert!(!app.last_tick_script_had_error());
    assert!(app.script_error().is_some());
    assert_eq!(app.snapshot().script_state.unwrap()["ticks"], 1);
}
