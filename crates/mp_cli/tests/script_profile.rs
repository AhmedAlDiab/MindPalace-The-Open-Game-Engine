//! Integration tests for `mp script profile`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mp_script_profile_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn script_profile_is_deterministic_distinguishes_cost_and_enforces_budget() {
    let dir = temp_dir("det");
    let light = dir.join("light.luau");
    let heavy = dir.join("heavy.luau");
    fs::write(
        &light,
        "--!strict\nlocal M = {}\nfunction M.on_tick(state, _dt)\n  state.n = (state.n or 0) + 1\nend\nreturn M\n",
    )
    .unwrap();
    fs::write(
        &heavy,
        "--!strict\nlocal M = {}\nfunction M.on_tick(state, _dt)\n  local s = 0\n  for i = 1, 2000 do s += i end\n  state.n = (state.n or 0) + s\nend\nreturn M\n",
    )
    .unwrap();

    // Repeat run byte-identical <= 8,192 B
    let run1 = Command::new(mp())
        .args(["script", "profile"])
        .arg(&light)
        .args(["--ticks", "10", "--seed", "7", "--json"])
        .output()
        .unwrap();
    let run2 = Command::new(mp())
        .args(["script", "profile"])
        .arg(&light)
        .args(["--ticks", "10", "--seed", "7", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        run1.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&run1.stdout),
        String::from_utf8_lossy(&run1.stderr)
    );
    assert_eq!(run1.stdout, run2.stdout);
    assert!(run1.stdout.len() <= 8_192);
    let lv: Value = serde_json::from_slice(&run1.stdout).expect("light json");
    assert_eq!(lv["ok"], true);
    assert_eq!(lv["ticks"], 10);
    assert_eq!(lv["over_budget"], false);
    assert_eq!(lv["script_errors"], 0);
    assert_eq!(lv["state_hash"].as_str().unwrap().len(), 16);

    // Heavy script must use strictly more instructions than light script
    let heavy_out = Command::new(mp())
        .args(["script", "profile"])
        .arg(&heavy)
        .args(["--ticks", "10", "--seed", "7", "--json"])
        .output()
        .unwrap();
    assert_eq!(heavy_out.status.code(), Some(0));
    let hv: Value = serde_json::from_slice(&heavy_out.stdout).expect("heavy json");
    assert!(
        hv["max_instructions"].as_u64().unwrap() > lv["max_instructions"].as_u64().unwrap(),
        "expected heavy {} > light {}",
        hv["max_instructions"],
        lv["max_instructions"]
    );

    // Over budget exits 3 with over_budget: true
    let over = Command::new(mp())
        .args(["script", "profile"])
        .arg(&heavy)
        .args([
            "--ticks",
            "10",
            "--seed",
            "7",
            "--max-instructions",
            "1",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(over.status.code(), Some(3));
    let ov: Value = serde_json::from_slice(&over.stdout).expect("over json");
    assert_eq!(ov["over_budget"], true);
    assert_eq!(ov["ok"], false);

    // Invalid --ticks 0 and missing script exit 2
    let bad_ticks = Command::new(mp())
        .args(["script", "profile"])
        .arg(&light)
        .args(["--ticks", "0", "--json"])
        .output()
        .unwrap();
    assert_eq!(bad_ticks.status.code(), Some(2));

    let missing = Command::new(mp())
        .args(["script", "profile"])
        .arg(dir.join("missing.luau"))
        .args(["--json"])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2));

    let _ = fs::remove_dir_all(&dir);
}
