//! Integration tests for `mp script run`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-script-run-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

#[test]
fn script_run_executes_standalone_luau_and_captures_logs_and_errors() {
    let dir = fixture_dir();
    let ok_script = dir.join("hello.luau");
    std::fs::write(
        &ok_script,
        "--!strict\nreturn { on_tick = function()\n    mp.log(\"hello from luau\")\nend }\n",
    )
    .unwrap();

    let out = Command::new(mp())
        .args([
            "script",
            "run",
            ok_script.to_str().unwrap(),
            "--ticks",
            "2",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["ticks"], 2);
    assert_eq!(v["error_count"], 0);
    let logs = v["logs"].as_array().unwrap();
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[0], "hello from luau");

    let bad_script = dir.join("boom.luau");
    std::fs::write(
        &bad_script,
        "--!strict\nreturn { on_tick = function()\n    error(\"kaboom\")\nend }\n",
    )
    .unwrap();
    let bad = Command::new(mp())
        .args([
            "script",
            "run",
            bad_script.to_str().unwrap(),
            "--ticks",
            "1",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    let bv: serde_json::Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert_eq!(bv["ok"], false);
    assert!(bv["error_count"].as_u64().unwrap() >= 1);
    assert!(
        bv["first_error"]["message"]
            .as_str()
            .unwrap()
            .contains("kaboom")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn validate_enforces_required_entities_from_manifest() {
    let dir = fixture_dir();
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::write(
        dir.join("mindpalace.toml"),
        "[project]\nname = \"req\"\nmain_scene = \"scenes/main.scene.json\"\n\n[validation]\nrequired_entities = [\"player\", \"hud\"]\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("scenes/main.scene.json"),
        r#"{ "name": "req", "canvas": { "width": 160, "height": 120 }, "root_entities": [{ "id": 1, "name": "player", "components": { "Transform": {} } }] }"#,
    )
    .unwrap();

    let fail = Command::new(mp())
        .args(["validate", dir.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(fail.status.code(), Some(1));
    let fv: serde_json::Value = serde_json::from_slice(&fail.stdout).unwrap();
    assert_eq!(fv["ok"], false);
    assert_eq!(fv["errors"][0]["code"], "MISSING_REQUIRED_ENTITY");
    assert!(fv["errors"][0]["message"].as_str().unwrap().contains("hud"));

    std::fs::write(
        dir.join("scenes/main.scene.json"),
        r#"{ "name": "req", "canvas": { "width": 160, "height": 120 }, "root_entities": [
            { "id": 1, "name": "player", "components": { "Transform": {} } },
            { "id": 2, "name": "hud", "components": { "Transform": {} } }
        ] }"#,
    )
    .unwrap();
    let ok = Command::new(mp())
        .args(["validate", dir.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stdout)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
