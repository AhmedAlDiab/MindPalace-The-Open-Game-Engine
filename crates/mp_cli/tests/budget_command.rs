//! Cross-platform integration tests for `mp budget`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-budget-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create fixture dir");
    std::fs::canonicalize(&dir).expect("canonicalize fixture dir")
}

#[test]
fn categorizes_assets_skips_scratch_dirs_and_enforces_ceilings() {
    let dir = fixture_dir();
    for sub in [
        "scenes", "scripts", "assets", ".git", ".mp", "target", "docs",
    ] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(dir.join("scenes/main.scene.json"), vec![b's'; 10]).unwrap();
    std::fs::write(dir.join("scripts/game.luau"), vec![b'l'; 20]).unwrap();
    std::fs::write(dir.join("assets/hero.png"), vec![b'p'; 30]).unwrap();
    std::fs::write(dir.join("assets/hit.wav"), vec![b'w'; 40]).unwrap();
    std::fs::write(dir.join("assets/ui.ttf"), vec![b'f'; 50]).unwrap();
    std::fs::write(dir.join("assets/cube.mpm2"), vec![b'm'; 60]).unwrap();
    // Scratch and docs directories must be ignored.
    std::fs::write(dir.join(".git/big.bin"), vec![b'x'; 500]).unwrap();
    std::fs::write(dir.join(".mp/cache.bin"), vec![b'y'; 500]).unwrap();
    std::fs::write(dir.join("target/out.bin"), vec![b'z'; 500]).unwrap();
    std::fs::write(dir.join("docs/screenshot.png"), vec![b'd'; 500]).unwrap();

    // Under budget -> exit 0.
    let r1 = Command::new(mp())
        .args([
            "budget",
            dir.to_str().unwrap(),
            "--max-bytes",
            "300",
            "--json",
        ])
        .output()
        .expect("run 1");
    let r2 = Command::new(mp())
        .args([
            "budget",
            dir.to_str().unwrap(),
            "--max-bytes",
            "300",
            "--json",
        ])
        .output()
        .expect("run 2");
    assert_eq!(r1.status.code(), Some(0));
    assert_eq!(r1.stdout, r2.stdout);
    assert!(r1.stdout.len() <= 16_384);
    let parsed: serde_json::Value = serde_json::from_slice(&r1.stdout).expect("json");
    assert_eq!(parsed["total_bytes"], 210);
    assert_eq!(parsed["headroom_bytes"], 90);
    assert_eq!(parsed["over_budget"], false);
    assert_eq!(parsed["categories"]["scenes"], 10);
    assert_eq!(parsed["categories"]["scripts"], 20);
    assert_eq!(parsed["categories"]["textures"], 30);
    assert_eq!(parsed["categories"]["audio"], 40);
    assert_eq!(parsed["categories"]["fonts"], 50);
    assert_eq!(parsed["categories"]["meshes"], 60);
    assert_eq!(parsed["largest_files"][0]["path"], "assets/cube.mpm2");
    assert_eq!(parsed["largest_files"][0]["bytes"], 60);

    // Over budget -> exit 3.
    let r_over = Command::new(mp())
        .args([
            "budget",
            dir.to_str().unwrap(),
            "--max-bytes",
            "100",
            "--json",
        ])
        .output()
        .expect("run over");
    assert_eq!(r_over.status.code(), Some(3));
    let over: serde_json::Value = serde_json::from_slice(&r_over.stdout).expect("json");
    assert_eq!(over["over_budget"], true);
    assert_eq!(over["headroom_bytes"], -110);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_dir_returns_exit_2() {
    let dir = fixture_dir();
    let missing = dir.join("missing");
    let r = Command::new(mp())
        .args(["budget", missing.to_str().unwrap(), "--json"])
        .output()
        .expect("missing dir");
    assert_eq!(r.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}
