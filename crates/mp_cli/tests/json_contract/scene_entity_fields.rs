use super::*;

fn write_scene(dir: &Path, body: &str) -> PathBuf {
    let scene = dir.join("scenes/main.scene.json");
    std::fs::create_dir_all(scene.parent().unwrap()).unwrap();
    std::fs::write(&scene, body).unwrap();
    scene
}

fn temp_project(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-entity-fields-{label}-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn scene_set_supports_entity_id_and_name_fields() {
    let dir = temp_project("valid");
    let body = r#"{
  "version": 1,
  "name": "entity-fields",
  "canvas": { "width": 360, "height": 640, "background": [0.0, 0.0, 0.0, 1.0] },
  "root_entities": [
    { "id": 1, "name": "player", "components": { "Transform": { "x": 10.0, "y": 20.0 } } },
    { "id": 2, "name": "child", "components": { "Parent": { "entity": 1 }, "Transform": { "x": 0.0, "y": 0.0 } } },
    { "components": { "Transform": { "x": 5.0, "y": 5.0 } } }
  ]
}
"#;
    let scene = write_scene(&dir, body);

    // 1. Set player.name (preserves single-line edit and routes to /root_entities/0/name).
    let out = Command::new(env!("CARGO_BIN_EXE_mp"))
        .args(["scene", "set"])
        .arg(&scene)
        .args(["player.name", "\"hero\"", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["pointer"], "/root_entities/0/name");
    assert_eq!(json["status"], "updated");

    // 2. Assign explicit id on auto-assigned entity (#3) by selector.
    let out = Command::new(env!("CARGO_BIN_EXE_mp"))
        .args(["scene", "set"])
        .arg(&scene)
        .args(["#3.id", "42", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["pointer"], "/root_entities/2/id");

    // Read the scene back and verify id 42 persisted, then address #42 in a follow-up edit.
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&scene).unwrap()).unwrap();
    assert_eq!(saved["root_entities"][2]["id"], 42);
    let out = Command::new(env!("CARGO_BIN_EXE_mp"))
        .args(["scene", "set"])
        .arg(&scene)
        .args(["#42.name", "\"auto_renamed\"", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["pointer"], "/root_entities/2/name");

    // 3. Clear optional name with null.
    let out = Command::new(env!("CARGO_BIN_EXE_mp"))
        .args(["scene", "set"])
        .arg(&scene)
        .args(["hero.name", "null", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["pointer"], "/root_entities/0/name");

    // 4. Reject invalid edits and preserve bytes exactly.
    let before = std::fs::read(&scene).unwrap();
    for (target, value) in [
        ("#1.name", "\"\""),
        ("#1.name", "\"   \""),
        ("#1.name", "123"),
        ("#1.id", "18446744073709551615"), // u64::MAX (ID_RESERVED)
        ("#1.id", "2"),                    // duplicate id
        ("#1.id", "99"),                   // breaks child Parent.entity (PARENT_MISSING)
        ("#1.id", "\"abc\""),              // invalid type
        ("#1.id.extra", "1"),              // trailing sub-path
        ("#1.components.name", "\"bad\""), // explicit components.name still rejected
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_mp"))
            .args(["scene", "set"])
            .arg(&scene)
            .args([target, value, "--json"])
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected exit 1 for {target}={value}, got {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["ok"], false);
        assert_eq!(
            std::fs::read(&scene).unwrap(),
            before,
            "bytes changed on {target}={value}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sim_and_snap_reject_ticks_above_max_sim_ticks() {
    let dir = temp_project("max-ticks");
    let body = r#"{
  "version": 1,
  "name": "max-ticks",
  "canvas": { "width": 64, "height": 64, "background": [0.0, 0.0, 0.0, 1.0] },
  "root_entities": []
}
"#;
    let scene = write_scene(&dir, body);
    let too_many = (mp_runtime::MAX_SIM_TICKS + 1).to_string();

    let sim_out = Command::new(env!("CARGO_BIN_EXE_mp"))
        .arg("sim")
        .arg(&scene)
        .args(["--ticks", &too_many, "--json"])
        .output()
        .unwrap();
    assert_eq!(
        sim_out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&sim_out.stdout)
    );
    let sim_json: serde_json::Value = serde_json::from_slice(&sim_out.stdout).unwrap();
    assert_eq!(sim_json["ok"], false);

    let snap_out = Command::new(env!("CARGO_BIN_EXE_mp"))
        .arg("snap")
        .arg(&scene)
        .args(["--tick", &too_many, "--out"])
        .arg(dir.join("out.png"))
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        snap_out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&snap_out.stdout)
    );
    let snap_json: serde_json::Value = serde_json::from_slice(&snap_out.stdout).unwrap();
    assert_eq!(snap_json["ok"], false);

    let _ = std::fs::remove_dir_all(&dir);
}
