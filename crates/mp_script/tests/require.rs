//! Integration tests for cached, cycle-guarded `require(...)` error handling.

use mp_script::{ScriptConfig, ScriptError, ScriptVm};

#[test]
fn require_caches_modules_and_reports_cycles_deterministically() {
    let root = std::env::temp_dir().join(format!("mp-script-require-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("create require root");
    std::fs::write(root.join("once.luau"), "return {}\n").expect("write module");
    std::fs::write(root.join("cycle.luau"), "return require('cycle')\n").expect("write cycle");
    std::fs::write(
        root.join("alias-cycle.luau"),
        "return require('./alias-cycle')\n",
    )
    .expect("write alias cycle");
    let vm = ScriptVm::new(ScriptConfig {
        root_dir: Some(root.clone()),
        ..ScriptConfig::default()
    })
    .expect("vm");

    let cached = vm
        .eval_chunk(
            "cache-test.luau",
            "local a = require('once') local b = require('./once') return rawequal(a, b)",
        )
        .expect("cached require");
    assert!(cached.as_boolean().unwrap());

    let cycle_error = || {
        vm.eval_chunk("cycle-test.luau", "return require('cycle')")
            .unwrap_err()
            .to_string()
    };
    let first = cycle_error();
    let second = cycle_error();
    assert!(first.contains("MP_REQUIRE_CYCLE: cycle.luau"), "{first}");
    assert_eq!(first, second);
    let alias_cycle = vm
        .eval_chunk("alias-cycle-test.luau", "return require('alias-cycle')")
        .unwrap_err()
        .to_string();
    assert!(
        alias_cycle.contains("MP_REQUIRE_CYCLE: alias-cycle.luau"),
        "{alias_cycle}"
    );
    std::fs::remove_dir_all(root).expect("remove require root");
}

#[test]
fn required_syntax_and_watchdog_errors_keep_the_required_filename() {
    let root =
        std::env::temp_dir().join(format!("mp-script-required-errors-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("create require root");
    std::fs::write(root.join("syntax.luau"), "local = broken\n").expect("write syntax error");
    std::fs::write(root.join("loop.luau"), "while true do end\n").expect("write loop");
    let vm = ScriptVm::new(ScriptConfig {
        root_dir: Some(root.clone()),
        instruction_limit_per_tick: 5_000,
        ..ScriptConfig::default()
    })
    .expect("vm");

    let syntax = vm
        .eval_chunk("parent.luau", "return require('syntax')")
        .unwrap_err();
    assert!(
        matches!(&syntax, ScriptError::Runtime(message) if message.contains("syntax.luau")),
        "{syntax:?}"
    );
    let watchdog = vm
        .eval_chunk("parent.luau", "return require('loop')")
        .unwrap_err();
    assert!(
        matches!(
            &watchdog,
            ScriptError::Runtime(message)
                if message.contains("loop.luau") && message.contains("instruction limit")
        ),
        "{watchdog:?}"
    );
    std::fs::remove_dir_all(root).expect("remove require root");
}

#[test]
fn virtual_asset_source_require_caches_cycles_and_blocks_escapes() {
    use mp_platform::assets::MemoryAssetSource;
    use std::sync::Arc;

    let mut source = MemoryAssetSource::new(64 * 1024, 16);
    source
        .insert("scripts/helper.luau", b"return { value = 42 }\n".to_vec())
        .expect("insert helper");
    source
        .insert(
            "scripts/sub/mod.luau",
            b"local h = require('helper') return { doubled = h.value * 2 }\n".to_vec(),
        )
        .expect("insert sub/mod");
    source
        .insert("scripts/cycle.luau", b"return require('cycle')\n".to_vec())
        .expect("insert cycle");

    let vm = ScriptVm::new(ScriptConfig {
        script_source: Some(Arc::new(source)),
        script_root_prefix: Some("scripts".to_owned()),
        ..ScriptConfig::default()
    })
    .expect("vm");

    let doubled = vm
        .eval_chunk("main.luau", "return require('sub/mod').doubled")
        .expect("virtual require");
    assert_eq!(doubled.as_integer(), Some(84));

    let cached = vm
        .eval_chunk(
            "cache.luau",
            "local a = require('helper') local b = require('./helper') return rawequal(a, b)",
        )
        .expect("cached require");
    assert_eq!(cached.as_boolean(), Some(true));

    let cycle = vm
        .eval_chunk("cyc.luau", "return require('cycle')")
        .unwrap_err()
        .to_string();
    assert!(cycle.contains("MP_REQUIRE_CYCLE: cycle.luau"), "{cycle}");

    let escape = vm
        .eval_chunk("esc.luau", "return require('../secret')")
        .unwrap_err();
    assert!(
        matches!(escape, ScriptError::SandboxViolation(_)),
        "{escape:?}"
    );
}
