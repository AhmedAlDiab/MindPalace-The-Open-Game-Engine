//! Real Luau type coverage. Set MP_REQUIRE_LUAU_ANALYZER=1 on the strict gate.

use std::collections::BTreeSet;

use mp_script::{MP_API_DECLARATION, check_script_source};
use serde_json::Value;

use super::super::luau_analyze_available;
use super::check;
use crate::scaffold_luau::STARTER_LUAU;

fn installed(test_name: &str) -> bool {
    let present = luau_analyze_available();
    assert!(
        present || std::env::var("MP_REQUIRE_LUAU_ANALYZER").as_deref() != Ok("1"),
        "MP_REQUIRE_LUAU_ANALYZER=1 requires luau-analyze --help to succeed"
    );
    if !present {
        eprintln!("[SKIP] {test_name}: luau-analyze not installed");
    }
    present
}

fn positive(test_name: &str, files: &[(&str, &str)]) {
    let expected = if installed(test_name) {
        "ok"
    } else {
        "not_installed"
    };
    let stage = check(files, true);
    assert_eq!(stage["luau_analyze"], expected, "{stage}");
    assert_eq!(stage["ok"], true, "{stage}");
    assert_eq!(stage["diagnostic_count"], 0);
}

fn type_error(files: &[(&str, &str)], file: &str, line: u32) -> Value {
    for (name, source) in files {
        let built_in = check_script_source(name, source);
        assert!(
            built_in.is_empty(),
            "unexpected Stage 1 error: {built_in:?}"
        );
    }
    let stage = check(files, true);
    assert_eq!(stage["ok"], false, "{stage}");
    assert_eq!(stage["luau_analyze"], "diagnostics", "{stage}");
    let errors = stage["diagnostics"].as_array().unwrap();
    assert!(!errors.is_empty());
    for error in errors {
        assert_eq!(error["code"], "MP_SCRIPT_TYPE", "{stage}");
        assert_eq!(error["file"], file, "{stage}");
        assert_eq!(error["line"], line, "{stage}");
        let message = error["message"].as_str().unwrap();
        assert!(message.starts_with("TypeError:"), "{stage}");
        assert!(!message.contains("Unknown global"), "{stage}");
        assert!(!message.contains("Unknown require"), "{stage}");
    }
    stage
}

const ALL_CALLS: &str = r#"--!strict
local id: number = mp.entity("player") or mp.spawn("player", 0, 1) or 1
local x, y = mp.pos(id)
local sx, sy = mp.scale(id)
mp.set_pos(id, x or 0, y or 0)
mp.set_scale(id, sx or 1, sy or 1)
mp.set_rot(id, mp.rot(id) or 0)
local _bx, _by, _bw, _bh = mp.bounds(id)
mp.set_visible(id, mp.visible(id) == true)
mp.set_frame(id, "idle")
mp.set_tint(id, 1, 1, 1, 1)
mp.set_alpha(id, 0.5)
mp.set_border(id, 1, 0, 0, 1, 2)
mp.set_corner_radius(id, 4)
mp.tween_pos(id, 0, 0, 1)
mp.stop_tween(id)
mp.camera_follow(id)
mp.camera_set_position(mp.cos(0), mp.sin(0))
mp.camera_set_zoom(1)
mp.camera_shake(mp.rng())
mp.tile_set(id, 0, 0, mp.tile_get(id, 0, 0) or 32)
mp.pick(0, 0)
mp.storage_set("key", mp.storage_get("key") or "value")
mp.storage_save("key", "value")
mp.storage_load("key")
mp.storage_poll()
mp.storage_delete("key")
local _queued: boolean = mp.storage_flush()
mp.log(tostring(mp.utc_secs() + mp.tick() + mp.dt()))
mp.play_note("sine", 440, 1, 0.5, "music")
mp.play_sfx(1)
mp.playtest_state("progress", mp.rng())
mp.haptic("tap")
mp.is_key_just_pressed("Space")
mp.key_down("KeyW")
mp.key_just_pressed("Space")
local _kjp: { string } = mp.keys_just_pressed()
local _kp: { string } = mp.keys_pressed()
mp.legend_add(id, 65, "bush", true)
mp.ui_color("score", 1, 1, 1, 1)
mp.ui_toggle("music", true)
mp.ui_disabled("button", false)
mp.ui_slider("volume", mp.rng_range(0, 1))
mp.ui_text("score", "42")
local _txt: string? = mp.ui_get_text("score")
mp.ui_visible("score", true)
local _wid: number? = mp.ui_widget_id("score")
local badge = mp.ui_create_badge("score", "42")
if badge then mp.ui_remove(badge) end
mp.scene_load("start")
mp.scene_push("menu")
mp.scene_pop()
return mp.despawn(id)
"#;

#[test]
fn scaffold_and_all_declared_calls_pass() {
    let declared: BTreeSet<_> = MP_API_DECLARATION
        .lines()
        .filter_map(|line| line.trim().split_once(": ("))
        .map(|(name, _)| name)
        .collect();
    let called: BTreeSet<_> = ALL_CALLS
        .split("mp.")
        .skip(1)
        .map(|call| call.split_once('(').unwrap().0)
        .collect();
    assert_eq!(declared.len(), 64);
    assert_eq!(called, declared);
    positive(
        "scaffold_and_all_declared_calls_pass",
        &[
            ("scripts/main.luau", STARTER_LUAU),
            ("scripts/bridge.luau", ALL_CALLS),
        ],
    );
}

#[test]
fn user_mp_api_alias_coexists_with_typed_bridge() {
    let source = r#"--!strict
type MpApi = { foo: number }
local value: MpApi = { foo = mp.tick() }
return mp.sin(value.foo)
"#;
    positive(
        "user_mp_api_alias_coexists_with_typed_bridge",
        &[("scripts/main.luau", source)],
    );
}

#[test]
fn root_relative_modules_resolve_from_nested_importers() {
    let main = r#"--!strict
local view = require("./views/panel.luau")
local time: number = view.time
return time
"#;
    let panel = r#"--!strict
local clock = require("lib\\clock")
local alias = require('./lib/./clock.luau')
local other = require( -- preserved
    --[[ root relative ]] 'lib/clock')
return { time = clock.now + alias.now + other.now }
"#;
    positive(
        "root_relative_modules_resolve_from_nested_importers",
        &[
            ("scripts/main.luau", main),
            ("scripts/views/panel.luau", panel),
            (
                "scripts/lib/clock.luau",
                "--!strict\nreturn { now = mp.dt() }\n",
            ),
        ],
    );
}

#[test]
fn wrong_type_arity_member_and_optional_results_fail_strict_analysis() {
    if !installed("wrong_type_arity_member_and_optional_results_fail_strict_analysis") {
        return;
    }
    let file = "scripts/main.luau";
    for expression in [
        "mp.set_pos(1, 'wrong', 3)",
        "mp.set_pos(1, 2)",
        "mp.storage_flush(nil)",
        "mp.not_a_bridge_member(1)",
        "mp.entity('missing') + 1",
    ] {
        let source = format!("--!strict\n-- diagnostic follows\nreturn {expression}\n");
        type_error(&[(file, &source)], file, 3);
    }
}

#[test]
fn nested_crlf_error_maps_to_original_line_after_long_comment() {
    if !installed("nested_crlf_error_maps_to_original_line_after_long_comment") {
        return;
    }
    let file = "scripts/lib/nested/bad.luau";
    let source = "\r\n--!strict\r\n--!nolint LocalUnused\r\n--[=[\r\n--!nocheck\r\n\
                  ]=] local n = mp.tick()\r\nreturn mp.sin('bad')\r\n";
    type_error(
        &[
            (
                "scripts/main.luau",
                "--!strict\nreturn require('lib/nested/bad')\n",
            ),
            (file, source),
        ],
        file,
        7,
    );
}

#[test]
fn required_module_retains_return_type_in_importer() {
    if !installed("required_module_retains_return_type_in_importer") {
        return;
    }
    let file = "scripts/views/panel.luau";
    let source = "--!strict\nlocal clock = require('lib/clock')\nreturn mp.log(clock.now)\n";
    let stage = type_error(
        &[
            (file, source),
            (
                "scripts/lib/clock.luau",
                "--!strict\nreturn { now = mp.tick() }\n",
            ),
        ],
        file,
        3,
    );
    let message = stage["diagnostics"][0]["message"].as_str().unwrap();
    assert!(
        message.contains("number") && message.contains("string"),
        "{stage}"
    );
}
