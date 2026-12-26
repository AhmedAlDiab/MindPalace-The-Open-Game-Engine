//! Integration tests for `mp schema <component>`, `mp validate` did-you-mean,
//! and `mp scene patch` nearest-pointer diagnostics.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-schema-hints-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn schema_component_introspects_structs_enums_and_suggests_typos() {
    let out = Command::new(mp())
        .args(["schema", "Transform", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(val["ok"], true);
    assert_eq!(val["component"], "Transform");
    assert_eq!(val["schema"], "2d");
    assert_eq!(val["kind"], "struct");
    let field_names: Vec<&str> = val["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert!(field_names.contains(&"x"));
    assert!(field_names.contains(&"y"));

    let txt = Command::new(mp())
        .args(["schema", "shapesdf"])
        .output()
        .unwrap();
    assert_eq!(txt.status.code(), Some(0));
    let text = String::from_utf8_lossy(&txt.stdout);
    assert!(text.contains("ShapeSdf (2d struct)"), "{text}");
    assert!(text.contains("corner_radius"), "{text}");

    let bad = Command::new(mp())
        .args(["schema", "Transfom", "--json"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    let err: serde_json::Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert_eq!(err["ok"], false);
    assert_eq!(err["error_code"], "UNKNOWN_COMPONENT");
    assert!(
        err["did_you_mean"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "Transform"),
        "expected Transform suggestion: {err}"
    );
}

#[test]
fn validate_suggests_did_you_mean_and_scene_patch_reports_nearest_pointer() {
    let dir = temp_dir("hints");
    let bad_scene = dir.join("bad.scene.json");
    std::fs::write(
        &bad_scene,
        r#"{"version":1,"name":"bad","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"name":"p","components":{"Transform":{"x":0,"y":0,"z_typo":1}}}]}"#,
    )
    .unwrap();
    let val_out = Command::new(mp())
        .args(["validate", bad_scene.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(val_out.status.code(), Some(1));
    let val: serde_json::Value = serde_json::from_slice(&val_out.stdout).unwrap();
    let hint = val["errors"][0]["hint"].as_str().unwrap_or("");
    assert!(hint.contains("valid here"), "unexpected hint: {hint}");

    let good_scene = dir.join("good.scene.json");
    std::fs::write(
        &good_scene,
        r#"{"version":1,"name":"good","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"name":"p","components":{"Transform":{"x":10,"y":20},"ShapeSdf":{"shape":"circle","size":[20,20]}}}]}"#,
    )
    .unwrap();
    let patch_out = Command::new(mp())
        .args([
            "scene",
            "patch",
            good_scene.to_str().unwrap(),
            r#"[{"op":"replace","path":"/root_entities/0/components/Transfom/x","value":42}]"#,
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(patch_out.status.code(), Some(1));
    let patch: serde_json::Value = serde_json::from_slice(&patch_out.stdout).unwrap();
    assert_eq!(patch["ok"], false);
    assert_eq!(patch["error_code"], "INVALID_PATCH_POINTER");
    assert_eq!(
        patch["nearest_valid_pointer"],
        "/root_entities/0/components"
    );
    assert_eq!(patch["failed_token"], "Transfom");
    let keys: Vec<&str> = patch["available_keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(keys, vec!["ShapeSdf", "Transform"]);
    assert!(
        patch["did_you_mean"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "Transform")
    );

    let oob_out = Command::new(mp())
        .args([
            "scene",
            "patch",
            good_scene.to_str().unwrap(),
            r#"[{"op":"replace","path":"/root_entities/5/name","value":"x"}]"#,
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(oob_out.status.code(), Some(1));
    let oob: serde_json::Value = serde_json::from_slice(&oob_out.stdout).unwrap();
    assert_eq!(oob["error_code"], "INVALID_PATCH_POINTER");
    assert_eq!(oob["nearest_valid_pointer"], "/root_entities");
    assert_eq!(oob["array_len"], 1);

    let _ = std::fs::remove_dir_all(&dir);
}
