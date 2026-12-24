//! Regression coverage for bounded and shared-alias state migration.

use mp_runtime::GameApp;
use mp_schema::{Canvas, Scene};
use mp_script::{ScriptConfig, ScriptPlugin};

fn test_scene() -> Scene {
    Scene {
        version: 1,
        name: "migration-regression".to_owned(),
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

const REPLACEMENT: &str = r#"--!strict
local M = {}
function M.on_reload(state)
    state.score = 99
end
function M.on_tick(state)
    mp.log("new-" .. tostring(state.score))
end
return M
"#;

fn assert_migration_rejected(initial: &str, name: &str) {
    let plugin = ScriptPlugin::from_source(name, initial, ScriptConfig::default());
    let mut app = GameApp::from_scene_with_plugin(test_scene(), 42, &plugin).expect("app");
    app.run_ticks(1);
    let mut bytes = [0u8; 256];
    let mut lengths = [0usize; 64];
    assert_eq!(app.drain_runtime_hook_logs(&mut bytes, &mut lengths), 1);
    assert_eq!(lengths[0], 5);
    assert_eq!(&bytes[..5], b"old-1");

    let err = app
        .reload_script(name, REPLACEMENT)
        .expect_err("deep migration must be rejected");
    assert!(err.contains("nesting"), "unexpected error: {err}");
    assert!(err.contains("depth"), "unexpected error: {err}");

    app.run_ticks(1);
    assert_eq!(app.drain_runtime_hook_logs(&mut bytes, &mut lengths), 1);
    assert_eq!(lengths[0], 5);
    assert_eq!(&bytes[..5], b"old-1");
}

#[test]
fn deep_state_migration_is_rejected_without_swapping_state_or_callbacks() {
    let initial = r#"--!strict
local M = {}
function M.on_init(state)
    local deep = {}
    local cur = deep
    for _ = 1, 80 do
        local nxt = {}
        cur.next = nxt
        cur = nxt
    end
    state.deep = deep
    state.score = 1
end
function M.on_tick(state)
    mp.log("old-" .. tostring(state.score))
end
return M
"#;
    assert_migration_rejected(initial, "deep.luau");
}

#[test]
fn deep_shared_alias_migration_is_rejected_without_swapping_state_or_callbacks() {
    let initial = r#"--!strict
local M = {}
function M.on_init(state)
    local alias = { marker = "shared" }
    state[1] = alias
    local chain = {}
    state[2] = chain
    local cur = chain
    for _ = 1, 62 do
        local nxt = {}
        cur.next = nxt
        cur = nxt
    end
    cur.next = alias
    state.score = 1
end
function M.on_tick(state)
    mp.log("old-" .. tostring(state.score))
end
return M
"#;
    assert_migration_rejected(initial, "alias.luau");
}
