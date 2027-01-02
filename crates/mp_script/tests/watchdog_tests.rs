//! Regression tests for the catchable Luau instruction-budget watchdog.

use mp_runtime::GameApp;
use mp_schema::Scene;
use mp_script::{ScriptConfig, ScriptError, ScriptPlugin, ScriptVm};

const LIMIT: u32 = 5_000;

fn limited_config() -> ScriptConfig {
    ScriptConfig {
        instruction_limit_per_tick: LIMIT,
        ..ScriptConfig::default()
    }
}

#[test]
fn pcall_catches_instruction_budget_error_without_aborting() {
    let vm = ScriptVm::new(limited_config()).expect("vm");
    let err = vm
        .eval_chunk(
            "catch.luau",
            "local _, err = pcall(function() while true do end end)\nreturn err",
        )
        .expect("pcall must catch the instruction budget error");
    let message = match err {
        mlua::Value::String(text) => text.to_str().expect("utf8 error string").to_owned(),
        other => panic!("expected caught error string, got {}", other.type_name()),
    };
    assert!(
        message.contains("instruction budget exceeded"),
        "unexpected caught error: {message}"
    );
    assert!(vm.last_instructions() >= LIMIT);

    // The counter is not reset by a caught error, but the next invocation starts
    // from a clean watchdog budget.
    let ok = vm
        .eval_chunk(
            "after.luau",
            "local s = 0 for i = 1, 20 do s += i end return s",
        )
        .expect("next invocation must reset");
    assert_eq!(ok.as_integer(), Some(210));
    assert!(vm.last_instructions() < LIMIT);
}

#[test]
fn caught_budget_does_not_disable_the_watchdog() {
    let vm = ScriptVm::new(limited_config()).expect("vm");
    let err = vm
        .eval_chunk(
            "catch_then_loop.luau",
            "pcall(function() while true do end end)\nwhile true do end",
        )
        .expect_err("the budget must remain enforced after a catch");
    assert_eq!(err, ScriptError::InstructionLimit);
}

#[test]
fn uncaught_infinite_loop_is_a_clean_instruction_limit_error() {
    let vm = ScriptVm::new(limited_config()).expect("vm");
    let err = vm
        .eval_chunk("loop.luau", "--!strict\nwhile true do end\n")
        .expect_err("infinite loop must trip the watchdog");
    assert_eq!(err, ScriptError::InstructionLimit);
    assert!(vm.last_instructions() >= LIMIT);
    let ok = vm
        .eval_chunk("ok.luau", "return 1 + 1")
        .expect("eval after watchdog error");
    assert_eq!(ok.as_integer(), Some(2));
}

#[test]
fn script_plugin_latches_watchdog_error_cleanly() {
    let source = "--!strict\nlocal M = {}\nfunction M.on_init(state) state.score = 1 end\nfunction M.on_tick(_state) while true do end end\nreturn M\n";
    let plugin = ScriptPlugin::from_source("spin.luau", source, limited_config());
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"watchdog","canvas":{"width":320,"height":240},"root_entities":[]}"#,
    )
    .expect("valid scene");
    let mut app = GameApp::from_scene_with_plugin(scene, 42, &plugin).expect("build app");
    app.step();
    let err = app
        .script_error()
        .expect("watchdog error must latch")
        .to_owned();
    assert!(err.contains("tick 1"), "unexpected error: {err}");
    assert!(err.contains("instruction limit"), "unexpected error: {err}");
    assert!(app.last_tick_script_had_error());
    app.step();
    assert_eq!(app.script_error(), Some(err.as_str()));
}

#[test]
fn on_init_infinite_loop_latches_budget_error_without_aborting() {
    let source = "--!strict\nlocal M = {}\nfunction M.on_init(_state) while true do end end\nfunction M.on_tick(_state) end\nreturn M\n";
    let plugin = ScriptPlugin::from_source("init_spin.luau", source, limited_config());
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"watchdog_init","canvas":{"width":320,"height":240},"root_entities":[]}"#,
    )
    .expect("valid scene");
    let mut app = GameApp::from_scene_with_plugin(scene, 7, &plugin).expect("build app");
    app.step();
    let err = app
        .script_error()
        .expect("on_init watchdog error must latch")
        .to_owned();
    assert!(err.contains("instruction limit"), "unexpected error: {err}");
    assert!(app.last_tick_script_had_error());
    assert!(app.last_tick_script_instructions() >= LIMIT);
    app.step();
    assert_eq!(app.script_error(), Some(err.as_str()));
}

#[test]
fn deep_recursion_and_pressure_loops_unwind_cleanly_and_recover() {
    let default_vm = ScriptVm::new(limited_config()).expect("default-mem vm");
    let rec_err = default_vm
        .eval_chunk(
            "rec.luau",
            "local function f(n) return f(n + 1) + 1 end return f(0)",
        )
        .expect_err("deep recursion must fail cleanly");
    assert!(
        matches!(
            rec_err,
            ScriptError::InstructionLimit | ScriptError::Runtime(_)
        ),
        "unexpected recursion error: {rec_err:?}"
    );
    let ok = default_vm
        .eval_chunk("ok_after_rec.luau", "return 40 + 2")
        .expect("vm must recover after deep recursion");
    assert_eq!(ok.as_integer(), Some(42));

    let vm = ScriptVm::new(ScriptConfig {
        instruction_limit_per_tick: LIMIT,
        memory_limit_bytes: 512 * 1024,
        ..ScriptConfig::default()
    })
    .expect("vm");

    // Tight compute + allocation loop under tight memory limit must terminate cleanly.
    let pressure_err = vm
        .eval_chunk(
            "pressure.luau",
            "local t = {} local s = string.rep('x', 128) for i = 1, 100000 do t[(i % 1024) + 1] = s .. tostring(i) end return #t",
        )
        .expect_err("allocation/compute loop must hit budget or memory limit");
    assert!(
        matches!(
            pressure_err,
            ScriptError::InstructionLimit | ScriptError::MemoryLimit
        ),
        "unexpected pressure error: {pressure_err:?}"
    );
    let ok_after = vm
        .eval_chunk("ok_after_pressure.luau", "return 100")
        .expect("vm must recover after pressure loop");
    assert_eq!(ok_after.as_integer(), Some(100));
}

#[test]
fn callback_budget_exhaustion_leaves_app_and_vm_recoverable() {
    let source = r#"--!strict
local M = {}
function M.on_init(state) state.ok = 0 end
function M.on_ui(state, _w, _k, _name)
    local acc = 0
    while true do
        acc += mp.sin(acc + 0.1)
    end
end
function M.on_tick(state, _dt)
    state.ok = (state.ok or 0) + mp.cos(0.5)
end
return M
"#;
    let plugin = ScriptPlugin::from_source("ui_spin.luau", source, limited_config());
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"watchdog_cb","canvas":{"width":320,"height":240},"root_entities":[],"ui":{"root":{"type":"button","name":"go","label":"Go"}}}"#,
    )
    .expect("valid scene");
    let mut app = GameApp::from_scene_with_plugin(scene, 11, &plugin).expect("build app");
    app.step();
    assert!(app.script_error().is_none());
    assert!(app.click_ui_widget("go"));
    app.step();
    let err = app
        .script_error()
        .expect("on_ui watchdog error must latch")
        .to_owned();
    assert!(err.contains("instruction limit"), "unexpected error: {err}");
    assert!(app.last_tick_script_had_error());
    assert!(app.last_tick_script_instructions() >= LIMIT);

    // Next tick runs normally without corrupting host state.
    app.step();
    assert!(!app.last_tick_script_had_error());
}
