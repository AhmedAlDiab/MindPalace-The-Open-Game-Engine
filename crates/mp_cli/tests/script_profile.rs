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

    // Over budget exits 3 with over_budget: true, exit_code: 3, and error.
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
    assert_eq!(ov["exit_code"], 3);
    assert!(
        ov["error"].as_str().is_some_and(|s| !s.is_empty()),
        "missing error field: {ov}"
    );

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

#[test]
fn script_profile_loads_project_scene_input_and_date() {
    let dir = temp_dir("proj");
    fs::create_dir_all(dir.join("scenes")).unwrap();
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::write(
        dir.join("mindpalace.toml"),
        "[project]\nname = \"prof\"\nmain_scene = \"scenes/main.scene.json\"\n[sim]\ndefault_seed = 9\ndefault_date = \"2026-04-05\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("scenes/main.scene.json"),
        r#"{"version":1,"name":"p","canvas":{"width":200,"height":200,"background":[0.0,0.0,0.0,1.0]},"root_entities":[{"id":1,"name":"hero","components":{"Transform":{"x":50.0,"y":60.0}}}]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("scripts/main.luau"),
        "--!strict\nlocal M = {}\nfunction M.on_init(state: any)\n  state.hero = mp.entity(\"hero\")\n  state.taps = 0\nend\nfunction M.on_gesture(state: any, kind: string, _x: number, _y: number, _dx: number, _dy: number)\n  if kind == \"tap\" then\n    state.taps += 1\n    local s = 0\n    for i = 1, 500 do s += i end\n    state.work = s\n  end\nend\nfunction M.on_tick(state: any, _dt: number)\n  if state.hero then\n    mp.set_pos(state.hero, 50 + state.taps * 10, 60)\n  end\nend\nreturn M\n",
    )
    .unwrap();
    let input_path = dir.join("tap.json");
    fs::write(
        &input_path,
        r#"{"events":[{"tick":2,"pointer_id":0,"x":10.0,"y":10.0,"phase":"down"},{"tick":2,"pointer_id":0,"x":10.0,"y":10.0,"phase":"up"}]}"#,
    )
    .unwrap();

    let base_out = Command::new(mp())
        .args(["script", "profile"])
        .arg(&dir)
        .args(["--ticks", "5", "--json"])
        .output()
        .unwrap();
    assert_eq!(base_out.status.code(), Some(0));
    let base: Value = serde_json::from_slice(&base_out.stdout).unwrap();
    assert_eq!(base["date"], "2026-04-05");

    let tap_out = Command::new(mp())
        .args(["script", "profile"])
        .arg(&dir)
        .args(["--ticks", "5", "--input"])
        .arg(&input_path)
        .args(["--date", "2026-07-08", "--json"])
        .output()
        .unwrap();
    assert_eq!(tap_out.status.code(), Some(0));
    let tap: Value = serde_json::from_slice(&tap_out.stdout).unwrap();
    assert_eq!(tap["date"], "2026-07-08");
    assert_ne!(
        base["state_hash"], tap["state_hash"],
        "project scene entity + --input tap must affect state_hash"
    );
    assert!(
        tap["max_instructions"].as_u64().unwrap() > base["max_instructions"].as_u64().unwrap(),
        "tap gesture work must raise max_instructions: tap={} base={}",
        tap["max_instructions"],
        base["max_instructions"]
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn script_profile_surfaces_first_runtime_error_message_and_tick() {
    let dir = temp_dir("err");
    let broken = dir.join("broken.luau");
    fs::write(
        &broken,
        "--!strict\nlocal M = {}\nfunction M.on_tick(_state, _dt)\n  error(\"boom_profile_err\")\nend\nreturn M\n",
    )
    .unwrap();
    let out = Command::new(mp())
        .args(["script", "profile"])
        .arg(&broken)
        .args(["--ticks", "3", "--seed", "7", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("error profile json");
    assert!(v["script_errors"].as_u64().unwrap() > 0, "{v}");
    assert_eq!(v["first_error"]["tick"], 1, "{v}");
    assert!(
        v["first_error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("boom_profile_err")),
        "{v}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn script_profile_reports_actual_dropped_ui_mutation_commands() {
    let dir = temp_dir("dropped");
    let overflow = dir.join("overflow.luau");
    fs::write(
        &overflow,
        "--!strict\nlocal M = {}\nfunction M.on_tick(_state, _dt)\n  for i = 1, 150 do\n    mp.ui_create_badge(\"w\" .. tostring(i), \"x\")\n  end\n  for i = 1, 150 do\n    mp.ui_text(\"w\" .. tostring(i), \"y\")\n    mp.ui_toggle(\"w\" .. tostring(i), true)\n  end\nend\nreturn M\n",
    )
    .unwrap();
    let out = Command::new(mp())
        .args(["script", "profile"])
        .arg(&overflow)
        .args(["--ticks", "1", "--seed", "7", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("overflow profile json");
    assert!(
        v["dropped_commands"].as_u64().unwrap_or(0) > 0,
        "expected dropped_commands > 0 when overflowing UI mutations, got: {v}"
    );
    let _ = fs::remove_dir_all(&dir);
}
