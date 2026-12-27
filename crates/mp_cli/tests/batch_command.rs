use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-batch-{}-{tag}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

fn parse_json(bytes: &[u8]) -> serde_json::Value {
    let text = String::from_utf8(bytes.to_vec()).expect("utf8 stdout");
    serde_json::from_str(text.trim()).unwrap_or_else(|e| panic!("bad json ({e}): {text:?}"))
}

fn valid_scene() -> &'static str {
    r#"{
  "version": 1,
  "name": "batch_demo",
  "canvas": { "width": 1080, "height": 2400, "background": [0.05, 0.05, 0.08, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "gap": 24,
      "children": [
        { "name": "play_btn", "type": "button", "label": "Play", "width": 300, "height": 180 },
        { "name": "opts_btn", "type": "button", "label": "Opts", "width": 300, "height": 180 }
      ]
    }
  },
  "root_entities": [
    {
      "id": 1,
      "name": "hero",
      "components": {
        "Transform": { "x": 540.0, "y": 1200.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [120.0, 120.0], "corner_radius": 10.0, "fill": [1.0, 0.4, 0.2, 1.0] }
      }
    }
  ]
}"#
}

#[test]
fn batch_compound_pipeline_passes_with_compact_envelope() {
    let dir = fixture_dir("ok");
    let scene = dir.join("scene.json");
    let spec = dir.join("verify.json");
    std::fs::write(&scene, valid_scene()).unwrap();
    std::fs::write(
        &spec,
        r#"{
  "scene": "scene.json",
  "patch": [
    { "op": "replace", "path": "/name", "value": "batch_patched" }
  ],
  "validate": true,
  "sim": { "ticks": 10, "seed": 7, "date": "2026-01-01" },
  "queries": ["play_btn above opts_btn", "hero inside_canvas"],
  "matrix": true,
  "snap": { "out": "out.png", "width": 270, "height": 600 }
}"#,
    )
    .unwrap();
    let out = Command::new(mp())
        .args(["verify", "--spec", spec.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout.clone()).unwrap();
    let json = parse_json(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true);
    assert_eq!(json["steps"], 6);
    assert!(
        stdout.trim().len() <= 80,
        "expected compact envelope, got {stdout:?}"
    );
    assert!(dir.join("out.png").is_file());
    assert!(
        std::fs::read_to_string(&scene)
            .unwrap()
            .contains("batch_patched")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn batch_atomic_rollback_and_dry_run_preserve_original_scene() {
    let dir = fixture_dir("rollback");
    let scene = dir.join("scene.json");
    let spec = dir.join("verify.json");
    let orig = valid_scene();
    std::fs::write(&scene, orig).unwrap();
    std::fs::write(
        &spec,
        r#"{
  "scene": "scene.json",
  "atomic": true,
  "patch": [{ "op": "replace", "path": "/name", "value": "should_rollback" }],
  "queries": ["opts_btn above play_btn"]
}"#,
    )
    .unwrap();
    let out = Command::new(mp())
        .args(["batch", spec.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    let json = parse_json(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{json}");
    assert_eq!(json["ok"], false);
    assert_eq!(json["failed_step"], "queries");
    assert_eq!(std::fs::read_to_string(&scene).unwrap(), orig);

    let dry_spec = dir.join("dry.json");
    std::fs::write(
        &dry_spec,
        r#"{
  "scene": "scene.json",
  "patch": [{ "op": "replace", "path": "/name", "value": "dry_only" }],
  "snap": { "out": "never.png", "width": 100, "height": 100 }
}"#,
    )
    .unwrap();
    let dry = Command::new(mp())
        .args([
            "verify",
            "--spec",
            dry_spec.to_str().unwrap(),
            "--dry-run",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(dry.status.code(), Some(0));
    assert_eq!(std::fs::read_to_string(&scene).unwrap(), orig);
    assert!(!dir.join("never.png").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn batch_rejects_traversal_unknown_fields_and_excess_ticks() {
    let dir = fixture_dir("reject");
    let sub = dir.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let scene = sub.join("scene.json");
    std::fs::write(&scene, valid_scene()).unwrap();
    std::fs::write(dir.join("escape.json"), valid_scene()).unwrap();
    let cases = [
        ("traversal", r#"{"scene":"../escape.json"}"#.to_owned()),
        (
            "snap_traversal",
            r#"{"scene":"scene.json","snap":{"out":"../x.png"}}"#.to_owned(),
        ),
        (
            "unknown",
            r#"{"scene":"scene.json","bogus":true}"#.to_owned(),
        ),
        (
            "ticks",
            format!(
                r#"{{"scene":"scene.json","sim":{{"ticks":{}}}}}"#,
                mp_runtime::MAX_SIM_TICKS + 1
            ),
        ),
    ];
    for (name, body) in cases {
        let spec = sub.join(format!("{name}.json"));
        std::fs::write(&spec, body).unwrap();
        let out = Command::new(mp())
            .args(["verify", "--spec", spec.to_str().unwrap(), "--json"])
            .output()
            .unwrap();
        let json = parse_json(&out.stdout);
        assert_eq!(out.status.code(), Some(1), "{name}: {json}");
        assert_eq!(json["ok"], false, "{name}: {json}");
        if name.contains("traversal") {
            let err = json["error"].as_str().unwrap_or("");
            assert!(
                err.contains("..") || err.contains("escape") || err.contains("relative"),
                "{name}: expected traversal error, got: {json}"
            );
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn batch_applies_manifest_sim_default_seed_and_date() {
    let dir = fixture_dir("defaults");
    let scene = dir.join("scene.json");
    let spec = dir.join("verify.json");
    std::fs::write(&scene, valid_scene()).unwrap();
    std::fs::write(
        dir.join("mindpalace.toml"),
        "[project]\nname = \"batch_defaults\"\nmain_scene = \"scene.json\"\n[sim]\ndefault_seed = 77\ndefault_date = \"2026-07-04\"\n",
    )
    .unwrap();
    std::fs::write(
        &spec,
        r#"{ "scene": "scene.json", "validate": true, "sim": { "ticks": 2 } }"#,
    )
    .unwrap();
    let batch_out = Command::new(mp())
        .args(["batch", spec.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    let batch_json = parse_json(&batch_out.stdout);
    assert_eq!(batch_out.status.code(), Some(0), "{batch_json}");
    let sim_out = Command::new(mp())
        .args([
            "sim",
            scene.to_str().unwrap(),
            "--ticks",
            "2",
            "--seed",
            "77",
            "--date",
            "2026-07-04",
            "--json",
        ])
        .output()
        .unwrap();
    let sim_json = parse_json(&sim_out.stdout);
    assert_eq!(sim_out.status.code(), Some(0), "{sim_json}");
    assert_eq!(batch_json["state_hash"], sim_json["state_hash"]);
    std::fs::remove_dir_all(dir).unwrap();
}
