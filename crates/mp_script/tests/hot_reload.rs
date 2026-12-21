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
