//! Integration tests for `mp sim --storage-dir`, `--storage-seed`, and `--dump-storage`.

use std::process::Command;

#[test]
fn sim_storage_dir_persists_across_runs() {
    let dir = std::env::temp_dir().join(format!("mp-cli-sim-storage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let storage = dir.join("storage");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let scene = dir.join("scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"store-test","canvas":{"width":64,"height":64,"background":[0,0,0,1]},"root_entities":[]}"#,
    )
    .expect("scene");

    let bin = env!("CARGO_BIN_EXE_mp");

    // Run 1: seed a key and verify --dump-storage emits it.
    let out1 = Command::new(bin)
        .args([
            "sim",
            scene.to_str().unwrap(),
            "--ticks",
            "1",
            "--storage-dir",
            storage.to_str().unwrap(),
            "--storage-seed",
            "score=42",
            "--dump-storage",
            "--json",
        ])
        .output()
        .expect("run 1");
    assert!(out1.status.success(), "run 1 failed: {:?}", out1);
    let json1: serde_json::Value = serde_json::from_slice(&out1.stdout).expect("json 1");
    assert_eq!(json1["storage"]["score"], "42");
    assert!(
        json1.get("probe").is_none(),
        "probe must be omitted by default"
    );

    // Persist slot file explicitly (as a plugin Save would) and verify Run 2 reads it back.
    std::fs::create_dir_all(&storage).expect("storage dir");
    std::fs::write(storage.join("score"), b"42").expect("write slot");

    let out2 = Command::new(bin)
        .args([
            "sim",
            scene.to_str().unwrap(),
            "--ticks",
            "1",
            "--storage-dir",
            storage.to_str().unwrap(),
            "--dump-storage",
            "--json",
        ])
        .output()
        .expect("run 2");
    assert!(out2.status.success(), "run 2 failed: {:?}", out2);
    let json2: serde_json::Value = serde_json::from_slice(&out2.stdout).expect("json 2");
    assert_eq!(json2["storage"]["score"], "42");
    assert_eq!(json1["state_hash"], json2["state_hash"]);

    let _ = std::fs::remove_dir_all(&dir);
}
