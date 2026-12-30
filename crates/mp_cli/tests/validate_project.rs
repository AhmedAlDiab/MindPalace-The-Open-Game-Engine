//! Integration tests for project-wide multi-scene validation and `MISSING_GLYPH` checks.

use std::fs;
use std::process::Command;

use serde_json::Value;

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

#[test]
fn validate_project_dir_fails_on_invalid_secondary_scene() {
    let dir = std::env::temp_dir().join(format!("mp-multi-scene-val-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("scenes")).unwrap();
    fs::write(
        dir.join("mindpalace.toml"),
        "[project]\nname = \"multi\"\nmain_scene = \"scenes/main.scene.json\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("scenes/main.scene.json"),
        r#"{"version":1,"name":"main","canvas":{"width":320,"height":240,"background":[0,0,0,1]},"root_entities":[]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("scenes/level2.scene.json"),
        r#"{"version":1,"name":"level2","bogus_field":true,"canvas":{"width":320,"height":240},"root_entities":[]}"#,
    )
    .unwrap();

    let out = Command::new(mp())
        .args(["validate", dir.to_str().unwrap(), "--json"])
        .output()
        .expect("run mp validate");
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(val["ok"], false);
    let errors = val["errors"].as_array().expect("errors array");
    assert!(
        errors.iter().any(|e| e["file"]
            .as_str()
            .is_some_and(|f| f.contains("scenes/level2.scene.json"))),
        "expected error naming scenes/level2.scene.json, got: {val}"
    );

    let _ = fs::remove_dir_all(&dir);
}
