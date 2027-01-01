//! VM-visible bridge surface and argument compatibility.

use mp_runtime::GameApp;
use mp_script::{MP_API_DECLARATION, ScriptConfig, ScriptError, ScriptVm, with_app_scope};

use super::test_scene;

fn declared_function_names(declaration: &str) -> Vec<&str> {
    let declaration = declaration.trim();
    let declaration = declaration
        .get(
            declaration
                .find("local mp: {")
                .expect("analysis-only mp binding")..,
        )
        .expect("declaration starts on a character boundary");
    let fields = declaration
        .strip_prefix("local mp: {")
        .and_then(|s| s.trim_end().strip_suffix("} = nil :: any"))
        .expect("analysis-only mp binding with an inline table type");
    let fields = fields.trim_matches(['\r', '\n']);
    let mut declared: Vec<_> = fields
        .lines()
        .map(|line| {
            let (key, signature) = line.trim().split_once(':').expect("one field per line");
            assert!(signature.contains(") -> "), "expected function: {line}");
            key
        })
        .collect();
    declared.sort_unstable();
    declared
}

fn registered_function_names() -> Vec<String> {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let mp = vm.load_module("inventory.luau", "return mp").expect("mp");
    let mut names: Vec<_> = mp
        .pairs::<String, mlua::Function>()
        .map(|entry| entry.expect("named function").0)
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn vm_registers_exactly_the_expected_mp_functions() {
    let names = registered_function_names();
    let declared = declared_function_names(MP_API_DECLARATION);
    // Compare sorted lists, not sets: duplicate declarations must fail too.
    assert_eq!(names, declared);
    assert_eq!(
        names,
        [
            "bounds",
            "camera_follow",
            "camera_set_position",
            "camera_set_zoom",
            "camera_shake",
            "cos",
            "despawn",
            "dt",
            "entity",
            "haptic",
            "is_key_just_pressed",
            "key_down",
            "key_just_pressed",
            "keys_just_pressed",
            "keys_pressed",
            "legend_add",
            "log",
            "pick",
            "play_note",
            "play_sfx",
            "playtest_state",
            "pos",
            "rng",
            "rng_range",
            "rot",
            "scale",
            "scene_load",
            "scene_pop",
            "scene_push",
            "set_alpha",
            "set_border",
            "set_corner_radius",
            "set_frame",
            "set_pos",
            "set_rot",
            "set_scale",
            "set_tint",
            "set_visible",
            "sin",
            "spawn",
            "stop_tween",
            "storage_delete",
            "storage_flush",
            "storage_get",
            "storage_load",
            "storage_poll",
            "storage_save",
            "storage_set",
            "tick",
            "tile_get",
            "tile_set",
            "tween_pos",
            "ui_color",
            "ui_create_badge",
            "ui_disabled",
            "ui_get_text",
            "ui_remove",
            "ui_slider",
            "ui_text",
            "ui_toggle",
            "ui_visible",
            "ui_widget_id",
            "utc_secs",
            "visible",
        ]
    );
}

#[test]
fn crlf_declaration_preserves_the_registered_function_inventory() {
    let crlf = MP_API_DECLARATION.replace('\n', "\r\n");
    let expected = declared_function_names(MP_API_DECLARATION);
    assert_eq!(expected, declared_function_names(&crlf));
    assert_eq!(registered_function_names(), expected);
}

#[test]
fn world_bridges_require_scope_while_pure_helpers_and_standalone_rng_work() {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    for call in [
        "mp.entity('player')",
        "mp.pos(7)",
        "mp.set_pos(7, 1, 2)",
        "mp.scale(7)",
        "mp.set_scale(7, 1, 1)",
        "mp.rot(7)",
        "mp.set_rot(7, 1)",
        "mp.visible(7)",
        "mp.set_visible(7, true)",
        "mp.spawn('player', 1, 2)",
        "mp.spawn()",
        "mp.spawn({}, 1 / 0, 'bad')",
        "mp.despawn(7)",
        "mp.camera_set_position(1, 2)",
        "mp.camera_follow(7)",
        "mp.camera_set_zoom(1)",
        "mp.camera_set_zoom({})",
        "mp.camera_shake(0.5)",
        "mp.camera_shake({})",
        "mp.camera_set_position({}, 0 / 0)",
        "mp.camera_follow({})",
        "mp.keys_just_pressed()",
        "mp.is_key_just_pressed('Space')",
        "mp.tile_get(7, 0, 0)",
        "mp.tile_get({}, 0 / 0, 'bad')",
        "mp.tile_set(7, 0, 0, 32)",
        "mp.tile_set({}, {}, {}, {})",
        "mp.legend_add(7, 65, 'bush', true)",
        "mp.legend_add({}, {}, {}, {})",
        "mp.set_frame(7, 'idle')",
        "mp.set_frame({}, string.char(255))",
        "mp.set_tint(7, 1, 0, 0, 1)",
        "mp.set_tint(false, 0 / 0)",
        "mp.tween_pos(7, 1, 2, 3)",
        "mp.tween_pos(7, {}, 0, -1)",
        "mp.stop_tween(7)",
        "mp.stop_tween()",
        "mp.scene_load('next.json')",
        "mp.scene_load({})",
        "mp.scene_push('overlay.json')",
        "mp.scene_push(string.char(255))",
        "mp.scene_pop()",
        "mp.scene_pop(nil)",
        "mp.storage_get('slot')",
        "mp.storage_get({})",
        "mp.storage_get()",
        "mp.storage_set('slot', 'value')",
        "mp.storage_set(nil, string.char(255))",
        "mp.storage_set()",
        "mp.storage_save('slot', 'value')",
        "mp.storage_save()",
        "mp.storage_load('slot')",
        "mp.storage_load()",
        "mp.storage_delete('slot')",
        "mp.storage_delete()",
        "mp.storage_flush()",
        "mp.storage_flush(nil)",
        "mp.storage_poll()",
        "mp.storage_poll(1)",
        "mp.tick()",
        "mp.dt()",
        "mp.playtest_state('won', 1)",
        "mp.playtest_state({}, 0 / 0)",
        "mp.utc_secs()",
        "mp.tick('bad')",
        "mp.dt({})",
        "mp.utc_secs(1, 'extra')",
        "mp.ui_text('x', 'y')",
        "mp.ui_get_text('score')",
        "mp.ui_widget_id('score')",
        "mp.ui_visible('x', true)",
        "mp.ui_create_badge('score', '0')",
        "mp.ui_create_badge({}, string.char(255))",
        "mp.ui_remove(65536)",
        "mp.ui_remove(0 / 0)",
        "mp.ui_toggle('sound', true)",
        "mp.ui_toggle({}, 0)",
        "mp.ui_slider('level', 1)",
        "mp.ui_slider(nil, 1 / 0)",
        "mp.ui_disabled('play', false)",
        "mp.ui_disabled()",
        "mp.ui_color('icon', 1, 1, 0, 1)",
        "mp.ui_color('bad', {})",
        "mp.set_pos(7, 0 / 0, 1)",
        "mp.set_scale(7, 1, 1 / 0)",
        "mp.set_rot(7, 0 / 0)",
        "mp.play_sfx(1, 0 / 0)",
        "mp.set_pos('bad', 1, 2)",
        "mp.play_sfx('bad', 1)",
        "mp.ui_text(1, 'y')",
        "mp.haptic('unknown_kind')",
        "mp.play_sfx(1)",
        "mp.play_sfx(1, nil, 1, 'music')",
        "mp.play_sfx({}, false, '1', {})",
        "mp.play_note('sine', 440, 0.1)",
        "mp.play_note(string.char(255), {}, false)",
        "mp.play_note()",
        "mp.haptic('tick')",
        "mp.entity()",
        "mp.set_scale()",
        "mp.set_visible({})",
        "mp.ui_visible(string.char(255))",
        "mp.despawn(false)",
    ] {
        let err = vm
            .eval_chunk("no-scope.luau", &format!("return {call}"))
            .expect_err("world bridge must require callback scope");
        assert_eq!(err, ScriptError::NoScope, "{call}: {err:?}");
    }
    let pure = vm
        .eval_chunk(
            "standalone.luau",
            "return {mp.sin(0), mp.cos(0), mp.rng(), mp.rng_range(2, 4)}",
        )
        .expect("pure helpers and standalone RNG");
    let values = pure.as_table().expect("table");
    assert_eq!(values.get::<f32>(1).unwrap(), 0.0);
    assert_eq!(values.get::<f32>(2).unwrap(), 1.0);
    assert!((0.0..1.0).contains(&values.get::<f32>(3).unwrap()));
    assert!((2..=4).contains(&values.get::<i64>(4).unwrap()));
}

#[test]
fn scoped_arguments_preserve_coercions_arity_and_misses() {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let mut app = GameApp::from_scene(test_scene(), 42).expect("app");
    let script = r#"--!strict
assert(mp.set_pos("7", "12", 34, "ignored"))
assert(mp.set_scale(7, "3", 4, true))
assert(mp.set_rot(7, "0.5", nil))
assert(mp.set_pos(7, 9) == false)
assert(mp.set_pos(7, 9, 1e100) == false)
assert(mp.set_scale(7, -1e100, 9) == false)
assert(mp.set_rot(7, 1e100) == false)
local x, y = mp.pos("7", false)
local sx, sy = mp.scale(7)
assert(x == 12 and y == 34 and sx == 3 and sy == 4 and mp.rot(7) == 0.5)
assert(select('#', mp.pos()) == 2 and select('#', mp.scale({})) == 2)
local a, b = mp.scale({})
assert(a == nil and b == nil and mp.rot() == nil)
assert(mp.set_visible(7) and mp.visible(7) == false)
assert(mp.set_visible(7, 0) and mp.visible(7) == true)
assert(mp.set_visible(7, nil) and mp.visible(7) == false)
local bad = string.char(255)
assert(mp.ui_text("label", 42) == false and mp.ui_text(bad, "ok") == false)
assert(mp.ui_text("label", bad) == false and mp.ui_visible(bad, true) == false)
assert(mp.entity(bad) == nil and mp.haptic(bad) == false)
assert(mp.despawn() == false and mp.play_sfx() == false)
"#;
    with_app_scope(&mut app, || vm.eval_chunk("arguments.luau", script)).expect("arguments");
    assert!(app.ui_mutations().is_empty());
}

#[test]
fn scoped_clocks_reject_even_one_nil_argument() {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let mut app = GameApp::from_scene(test_scene(), 42).expect("app");
    with_app_scope(&mut app, || {
        for name in ["tick", "dt", "utc_secs"] {
            vm.eval_chunk("clock.luau", &format!("return mp.{name}()"))
                .expect("clock");
            let err = vm
                .eval_chunk("clock.luau", &format!("return mp.{name}(nil)"))
                .expect_err("explicit nil is not an empty argument list");
            assert!(
                matches!(err, ScriptError::Runtime(msg) if msg.contains("expected no arguments"))
            );
        }
    });
}

struct TickOnDrop(std::sync::mpsc::Sender<Result<(), ScriptError>>);

impl Drop for TickOnDrop {
    fn drop(&mut self) {
        // A second VM on this thread must not see the app borrowed by despawn.
        let result = ScriptVm::new(ScriptConfig::default())
            .and_then(|vm| vm.eval_chunk("drop.luau", "return mp.tick()").map(|_| ()));
        let _ = self.0.send(result);
    }
}

#[test]
fn despawn_hides_app_from_component_drop_then_restores_it() {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    let mut app = GameApp::from_scene(test_scene(), 42).expect("app");
    let entity = app.entity(mp_core::StableId(7)).expect("player");
    let (tx, rx) = std::sync::mpsc::channel();
    app.world_mut()
        .world_mut()
        .insert_one(entity, TickOnDrop(tx))
        .expect("attach component");

    with_app_scope(&mut app, || {
        vm.eval_chunk("despawn.luau", "assert(mp.despawn(7))")
            .expect("despawn");
        let reentry = rx.try_recv().expect("component dropped");
        assert_eq!(reentry, Err(ScriptError::NoScope));
        vm.eval_chunk("restored.luau", "assert(mp.tick() == 0)")
            .expect("scope restored after despawn");
    });
}
