//! Scene requests from a live plugin, including the runtime's deferred commit boundary.

use std::path::Path;
use std::sync::{Arc, Mutex};

use mp_platform::AssetSource;
use mp_runtime::GameApp;
use mp_script::{ScriptConfig, ScriptPlugin};

#[path = "scenes/paths.rs"]
mod paths;

const BASE: &str = r#"{"version":1,"name":"base","canvas":{"width":200,"height":400},
    "root_entities":[{"id":1,"name":"hero","components":{"Transform":{"x":1,"y":2}}}]}"#;
const NEXT: &str = r#"{"version":1,"name":"next","canvas":{"width":200,"height":400},
    "root_entities":[{"id":2,"name":"hero","components":{"Transform":{"x":3,"y":4}}}]}"#;

#[derive(Default)]
struct VirtualScenes(Mutex<Vec<String>>);

impl AssetSource for VirtualScenes {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let path = path.to_str().unwrap();
        self.0.lock().unwrap().push(path.to_owned());
        match path {
            "missing.json" => Err(std::io::ErrorKind::NotFound.into()),
            "broken.json" => Ok(b"not json".to_vec()),
            _ => Ok(NEXT.as_bytes().to_vec()),
        }
    }
}

fn plugin(body: &str) -> ScriptPlugin {
    let source = format!(
        r#"--!strict
        local count = 0
        return {{ on_tick = function(state, dt)
            count += 1
            state.n = (state.n or 0) + 1
            assert(count == state.n)
            local n = state.n
            {body}
            state.done = n
        end }}"#
    );
    ScriptPlugin::from_source("scenes.luau", source, ScriptConfig::default())
}

fn app(source: Arc<dyn AssetSource>, body: &str) -> GameApp {
    GameApp::from_scene_with_source_and_plugin(
        serde_json::from_str(BASE).unwrap(),
        7,
        source,
        "nested/main.json",
        &plugin(body),
    )
    .unwrap()
}

fn step(app: &mut GameApp, tick: usize) {
    app.step();
    let state = app.snapshot().script_state.unwrap();
    assert_eq!(state["done"], tick, "plugin failed: {state}");
}

#[test]
fn load_supersedes_stack_and_restarts_pending_swap() {
    let assets = Arc::new(VirtualScenes::default());
    let mut game = app(
        assets.clone(),
        r#"
        if n == 1 then
            assert(mp.scene_push('overlay.json'))
            assert(mp.scene_load('missing.json'))
        elseif n == 5 then
            assert(mp.scene_load('levels/next.json'))
        end
        if mp.entity('hero') == 1 then
            assert(not mp.scene_push('overlay.json'))
            assert(not mp.scene_load('../bad.json'))
        else
            assert(mp.entity('hero') == 2 and mp.pos(1) == nil)
            assert(mp.set_pos(mp.entity('hero'), 8, 9))
        end"#,
    );
    let mut control = app(
        Arc::new(VirtualScenes::default()),
        "if n == 1 then assert(mp.scene_load('next.json')) end",
    );
    let midpoint = (1..=60)
        .find(|&n| {
            step(&mut control, n);
            control.scene_revision() == 1
        })
        .unwrap();
    assert!(midpoint > 5);
    for n in 1..midpoint + 4 {
        step(&mut game, n);
        assert_eq!(game.scene_revision(), 0);
        assert!(assets.0.lock().unwrap().is_empty());
    }
    step(&mut game, midpoint + 4);
    assert_eq!(game.scene_revision(), 1);
    assert_eq!(game.scene_depth(), 1);
    assert_eq!(*assets.0.lock().unwrap(), ["levels/next.json"]);
    step(&mut game, midpoint + 5);
    assert!(game.take_scene_error().is_none());
}

#[test]
fn stack_commits_after_callback_and_enforces_limits() {
    let assets = Arc::new(VirtualScenes::default());
    let mut game = app(
        assets.clone(),
        r#"
        if n == 1 then
            assert(mp.scene_pop() == false)
            assert(mp.set_pos(mp.entity('hero'), 21, 22))
        end
        if n <= 7 then
            assert(mp.scene_push('overlay.json') == true)
            assert(mp.scene_push('other.json') == false and not mp.scene_pop())
            assert(mp.scene_load('/bad.json') == false)
            if n == 1 then assert(mp.entity('hero') == 1) end
        elseif n == 8 then
            assert(mp.scene_push('too-deep.json') == false)
        elseif n <= 15 then
            assert(mp.scene_pop(nil) == false and mp.scene_pop() == true)
            assert(not mp.scene_pop() and not mp.scene_push('other.json'))
            assert(mp.entity('hero') == 2)
        else
            assert(mp.scene_pop() == false and mp.pos(mp.entity('hero')) == 21)
        end"#,
    );
    for (i, depth) in [2, 3, 4, 5, 6, 7, 8, 8, 7, 6, 5, 4, 3, 2, 1, 1]
        .into_iter()
        .enumerate()
    {
        step(&mut game, i + 1);
        assert_eq!(game.scene_depth(), depth);
        assert!(game.take_scene_error().is_none());
    }
    assert_eq!(assets.0.lock().unwrap().len(), 7);
    assert_eq!(game.scene_revision(), 14);
}

#[test]
fn deferred_failures_keep_active_world_and_paused_stack() {
    let mut game = app(
        Arc::new(VirtualScenes::default()),
        r#"
        if n == 1 then
            assert(mp.scene_push('overlay.json'))
        elseif n == 2 then
            assert(mp.set_pos(mp.entity('hero'), 44, 55))
            assert(mp.scene_push('missing.json'))
        elseif n == 3 then
            assert(mp.scene_pop())
            assert(mp.scene_load('broken.json'))
            assert(not mp.scene_pop())
        elseif n == 61 then
            assert(mp.scene_pop())
        elseif n == 62 then
            assert(mp.entity('hero') == 1)
        else
            assert(mp.pos(mp.entity('hero')) == 44)
        end"#,
    );
    step(&mut game, 1);
    let revision = game.asset_revision();
    step(&mut game, 2);
    assert!(game.take_scene_error().is_some());
    assert!(game.take_scene_error().is_none());
    let mut errors = Vec::new();
    for n in 3..=60 {
        step(&mut game, n);
        if let Some(error) = game.take_scene_error() {
            assert!(n > 3 && error.contains("validation"), "{error}");
            errors.push(error);
        }
        assert_eq!(game.scene_depth(), 2);
        assert_eq!(game.scene_revision(), 1);
        assert_eq!(game.asset_revision(), revision);
    }
    assert_eq!(errors.len(), 1);
    step(&mut game, 61);
    assert_eq!(game.scene_depth(), 1);
    step(&mut game, 62);
}
