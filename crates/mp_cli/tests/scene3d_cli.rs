//! CLI contract tests for `mp schema digest --3d` and `.scene3d.json` validation.

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

#[test]
fn schema_digest_3d_stays_under_budget_and_2d_is_unchanged() {
    let out_2d = Command::new(mp())
        .args(["schema", "digest"])
        .output()
        .expect("2d digest");
    assert_eq!(out_2d.status.code(), Some(0));
    let expected_2d = include_str!("fixtures/schema-digest.txt");
    assert_eq!(
        String::from_utf8(out_2d.stdout).expect("utf8"),
        expected_2d,
        "core 2D schema digest must remain byte-identical"
    );

    let out_3d = Command::new(mp())
        .args(["schema", "digest", "--3d"])
        .output()
        .expect("3d digest");
    assert_eq!(out_3d.status.code(), Some(0));
    let text_3d = String::from_utf8(out_3d.stdout).expect("utf8");
    assert!(
        text_3d.len() <= 1024,
        "3D digest exceeded 1024 B: {} B\n{text_3d}",
        text_3d.len()
    );
    assert!(text_3d.contains("Camera3d"));
    assert!(text_3d.contains("Mesh3d"));

    let out_3d_json = Command::new(mp())
        .args(["schema", "digest", "--3d", "--json"])
        .output()
        .expect("3d json digest");
    assert_eq!(out_3d_json.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out_3d_json.stdout).expect("valid json");
    assert!(v.is_object());
}

#[test]
fn validate_routes_scene3d_json_cleanly() {
    let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp_scene3d_cli_{}_{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(dir.join("assets/hero.mesh"), b"MPM1").unwrap();

    let good = dir.join("level.scene3d.json");
    fs::write(
        &good,
        r#"{"version":1,"camera":{"eye":[0,2,6],"target":[0,0,0],"fov_deg":50.0},"entities":[{"id":"hero","mesh":{"src":"assets/hero.mesh"}}]}"#,
    )
    .unwrap();
    let out = Command::new(mp())
        .args(["validate", good.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["entities"], 1);

    let bad = dir.join("bad.scene3d.json");
    fs::write(
        &bad,
        r#"{"version":1,"camera":{"eye":[0,2,6],"target":[0,0,0]},"entities":[{"id":"x","mesh":{"src":"../escape.mesh"}}]}"#,
    )
    .unwrap();
    let out_bad = Command::new(mp())
        .args(["validate", bad.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(out_bad.status.code(), Some(1));
    let vb: Value = serde_json::from_slice(&out_bad.stdout).expect("json");
    assert_eq!(vb["ok"], false);

    let missing = dir.join("missing.scene3d.json");
    fs::write(
        &missing,
        r#"{"version":1,"camera":{"eye":[0,2,6],"target":[0,0,0]},"entities":[{"id":"m","mesh":{"src":"assets/nope.mesh"}}]}"#,
    )
    .unwrap();
    let out_missing = Command::new(mp())
        .args(["validate", missing.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(out_missing.status.code(), Some(1));
    let vm: Value = serde_json::from_slice(&out_missing.stdout).expect("json");
    assert_eq!(vm["errors"][0]["code"], "MISSING_ASSET");
    assert!(
        vm["errors"][0]["hint"].as_str().is_some(),
        "expected hint field on 3D MISSING_ASSET error: {vm}"
    );

    let _ = fs::remove_dir_all(&dir);
}
