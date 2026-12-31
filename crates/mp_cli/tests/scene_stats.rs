//! Integration tests for `mp scene stats`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp_scene_stats_{tag}_{}_{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn stats_output(scene: &Path, cwd: Option<&Path>) -> Output {
    let mut cmd = Command::new(mp());
    if let Some(cwd) = cwd {
        cmd.current_dir(cwd);
    }
    cmd.args(["scene", "stats"])
        .arg(scene)
        .args(["--strict-assets", "--json"])
        .output()
        .unwrap()
}

#[test]
fn scene_stats_counts_is_deterministic_and_enforces_strict_assets() {
    let dir = temp_dir("valid");
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(dir.join("mindpalace.toml"), "[project]\nname = \"demo\"\n").unwrap();
    fs::write(dir.join("assets/hero.png"), b"png").unwrap();

    let scene = dir.join("main.scene.json");
    fs::write(
        &scene,
        r#"{
  "root_entities": [
    {
      "id": 1,
      "components": {
        "Transform": { "x": 0, "y": 0 },
        "Sprite": { "texture": "assets/hero.png" }
      },
      "children": [
        { "id": 2, "components": { "Transform": { "x": 1, "y": 2 } } }
      ]
    }
  ],
  "ui": [
    { "kind": "label", "text": "Score" }
  ]
}"#,
    )
    .unwrap();

    let out1 = Command::new(mp())
        .args(["scene", "stats"])
        .arg(&scene)
        .args(["--strict-assets", "--json"])
        .output()
        .unwrap();
    let out2 = Command::new(mp())
        .args(["scene", "stats"])
        .arg(&scene)
        .args(["--strict-assets", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        out1.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out1.stdout),
        String::from_utf8_lossy(&out1.stderr)
    );
    assert_eq!(out1.stdout, out2.stdout);
    assert!(out1.stdout.len() <= 8_192);
    let v: Value = serde_json::from_slice(&out1.stdout).expect("stats json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["entity_count"], 2);
    assert_eq!(v["entity_limit"], 100_000);
    assert_eq!(v["components"]["Transform"], 2);
    assert_eq!(v["components"]["Sprite"], 1);
    assert_eq!(v["ui_widget_count"], 1);
    assert_eq!(v["ui_widget_limit"], 256);
    assert_eq!(v["ui_text_count"], 1);
    assert_eq!(v["ui_text_limit"], 128);
    assert_eq!(v["asset_refs"], serde_json::json!(["assets/hero.png"]));
    assert_eq!(v["missing_assets"], serde_json::json!([]));

    // Missing asset exits 3 with --strict-assets
    fs::write(
        &scene,
        r#"{
  "root_entities": [
    { "id": 1, "components": { "Sprite": { "texture": "assets/missing.png" } } }
  ]
}"#,
    )
    .unwrap();
    let miss = Command::new(mp())
        .args(["scene", "stats"])
        .arg(&scene)
        .args(["--strict-assets", "--json"])
        .output()
        .unwrap();
    assert_eq!(miss.status.code(), Some(3));
    let mv: Value = serde_json::from_slice(&miss.stdout).expect("miss json");
    assert_eq!(mv["ok"], false);
    assert_eq!(mv["exit_code"], 3);
    assert_eq!(mv["error"], "missing referenced scene assets");
    assert_eq!(
        mv["missing_assets"],
        serde_json::json!(["assets/missing.png"])
    );

    // Escaping asset path exits 3 with --strict-assets
    fs::write(
        &scene,
        r#"{
  "root_entities": [
    { "id": 1, "components": { "Sprite": { "texture": "../secret.png" } } }
  ]
}"#,
    )
    .unwrap();
    let esc = Command::new(mp())
        .args(["scene", "stats"])
        .arg(&scene)
        .args(["--strict-assets", "--json"])
        .output()
        .unwrap();
    assert_eq!(esc.status.code(), Some(3));
    let ev: Value = serde_json::from_slice(&esc.stdout).expect("esc json");
    assert_eq!(ev["ok"], false);
    assert_eq!(ev["exit_code"], 3);
    assert_eq!(ev["error"], "missing referenced scene assets");
    assert_eq!(ev["missing_assets"], serde_json::json!(["../secret.png"]));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scene_stats_parses_v1_instances_filled_stacks_and_text_only_counting() {
    let dir = temp_dir("v1");
    fs::write(dir.join("mindpalace.toml"), "[project]\nname = \"v1\"\n").unwrap();
    let scene = dir.join("main.scene.json");
    fs::write(
        &scene,
        r#"{
  "version": 1,
  "name": "stats_v1",
  "canvas": { "width": 160, "height": 240, "background": [0.0, 0.0, 0.0, 1.0] },
  "prefabs": {
    "coin": { "components": { "Transform": { "x": 0, "y": 0 } } }
  },
  "instances": [
    { "prefab": "coin", "fields": ["x", "y"], "rows": [[10, 20], [30, 40]] }
  ],
  "root_entities": [
    { "id": 1, "name": "hero", "components": { "Transform": { "x": 5, "y": 5 } } }
  ],
  "ui": {
    "root": {
      "type": "stack",
      "children": [
        { "type": "stack", "fill": [0.1, 0.2, 0.3, 1.0], "children": [] },
        { "type": "button", "label": "Play" },
        { "type": "text", "text": "Score" }
      ]
    }
  }
}"#,
    )
    .unwrap();
    let out = Command::new(mp())
        .args(["scene", "stats"])
        .arg(&scene)
        .args(["--json"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("stats v1 json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["entity_count"], 3);
    assert_eq!(v["components"]["Transform"], 3);
    assert_eq!(v["ui_widget_count"], 2);
    assert_eq!(v["ui_text_count"], 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scene_stats_nested_scene_parent_assets_sort_and_reject_escapes() {
    let ws = temp_dir("nested");
    let project = ws.join("proj");
    fs::create_dir_all(project.join("scenes/deep")).unwrap();
    fs::create_dir_all(project.join("assets")).unwrap();
    fs::write(project.join("mindpalace.toml"), "[project]\nname = \"n\"\n").unwrap();
    for name in ["a.png", "z.png"] {
        fs::write(project.join("assets").join(name), b"png").unwrap();
    }
    fs::write(ws.join("secret.png"), b"secret").unwrap();
    let scene = project.join("scenes/deep/main.scene.json");
    let body = r#"{"root_entities":[{"id":1,"components":{"Sprite":{"texture":"../../assets/z.png"},"Backdrop":{"atlas":"../../assets/a.png"}}}]}"#;
    fs::write(&scene, body).unwrap();
    let out = stats_output(&scene, None);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stdout.len() <= 8_192);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        v["asset_refs"],
        serde_json::json!(["../../assets/a.png", "../../assets/z.png"])
    );
    assert_eq!(v["missing_assets"], serde_json::json!([]));
    let escape =
        r#"{"root_entities":[{"id":1,"components":{"Sprite":{"texture":"../../../secret.png"}}}]}"#;
    fs::write(&scene, escape).unwrap();
    let esc = stats_output(&scene, None);
    assert_eq!(esc.status.code(), Some(3));
    assert!(esc.stdout.len() <= 8_192);
    let ev: Value = serde_json::from_slice(&esc.stdout).unwrap();
    assert_eq!(ev["ok"], false);
    assert_eq!(ev["exit_code"], 3);
    assert_eq!(
        ev["missing_assets"],
        serde_json::json!(["../../../secret.png"])
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn scene_stats_resolves_standalone_relative_scenes() {
    let dir = temp_dir("standalone");
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::create_dir_all(dir.join("scenes/art")).unwrap();
    fs::write(dir.join("assets/hero.png"), b"png").unwrap();
    fs::write(dir.join("scenes/art/level.png"), b"png").unwrap();
    let root =
        r#"{"root_entities":[{"id":1,"components":{"Sprite":{"texture":"assets/hero.png"}}}]}"#;
    let nested =
        r#"{"root_entities":[{"id":1,"components":{"Sprite":{"texture":"art/level.png"}}}]}"#;
    fs::write(dir.join("main.scene.json"), root).unwrap();
    fs::write(dir.join("scenes/level.scene.json"), nested).unwrap();
    for (arg, expected) in [
        ("main.scene.json", "assets/hero.png"),
        ("scenes/level.scene.json", "art/level.png"),
    ] {
        let out = stats_output(Path::new(arg), Some(&dir));
        assert_eq!(
            out.status.code(),
            Some(0),
            "{arg}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stdout.len() <= 8_192);
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["asset_refs"], serde_json::json!([expected]));
        assert_eq!(v["missing_assets"], serde_json::json!([]));
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg_attr(windows, ignore = "Unix symlink test")]
fn scene_stats_rejects_symlink_escape() {
    #[cfg(unix)]
    {
        let ws = temp_dir("symlink");
        let project = ws.join("proj");
        fs::create_dir_all(project.join("assets")).unwrap();
        fs::write(project.join("mindpalace.toml"), "[project]\nname = \"s\"\n").unwrap();
        fs::write(ws.join("secret.png"), b"secret").unwrap();
        let link = project.join("assets/link.png");
        std::os::unix::fs::symlink(ws.join("secret.png"), link).unwrap();
        let scene = project.join("main.scene.json");
        let body =
            r#"{"root_entities":[{"id":1,"components":{"Sprite":{"texture":"assets/link.png"}}}]}"#;
        fs::write(&scene, body).unwrap();
        let out = stats_output(&scene, None);
        assert_eq!(out.status.code(), Some(3));
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["missing_assets"], serde_json::json!(["assets/link.png"]));
        let _ = fs::remove_dir_all(&ws);
    }
}
