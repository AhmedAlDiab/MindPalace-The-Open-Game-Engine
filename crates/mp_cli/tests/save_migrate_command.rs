//! Integration tests for `mp save migrate --dry-run`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-save-migrate-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn dry_run_reports_chains_touched_fields_and_leaves_files_untouched() {
    let dir = temp_dir("corpus");
    let migrations = dir.join("save_migrations.json");
    std::fs::write(
        &migrations,
        r#"[
  {"from":1,"to":2,"ops":[{"op":"rename","from":"pts","to":"score"},{"op":"set_default","field":"lives","value":3}]},
  {"from":2,"to":3,"ops":[{"op":"remove","field":"legacy_flag"}]}
]"#,
    )
    .unwrap();
    let slot_v1 = dir.join("slot_v1.json");
    let slot_v3 = dir.join("slot_v3.json");
    let v1_bytes = br#"{"version":1,"data":{"pts":42,"legacy_flag":true}}"#;
    std::fs::write(&slot_v1, v1_bytes).unwrap();
    std::fs::write(&slot_v3, br#"{"version":3,"data":{"score":99,"lives":3}}"#).unwrap();

    let out = Command::new(mp())
        .args([
            "save",
            "migrate",
            dir.to_str().unwrap(),
            "--dry-run",
            "--target",
            "3",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(val["ok"], true);
    assert_eq!(val["dry_run"], true);
    assert_eq!(val["target"], 3);
    assert_eq!(val["known_versions"], serde_json::json!([1, 2, 3]));
    assert_eq!(val["slot_count"], 2);
    assert_eq!(val["slots"][0]["status"], "migratable");
    assert_eq!(val["slots"][0]["chain"].as_array().unwrap().len(), 2);
    assert_eq!(
        val["slots"][0]["chain"][0]["touched_fields"],
        serde_json::json!(["lives", "pts", "score"])
    );
    assert_eq!(
        val["slots"][0]["chain"][1]["touched_fields"],
        serde_json::json!(["legacy_flag"])
    );
    assert_eq!(val["slots"][1]["status"], "up_to_date");
    // Files must remain byte-identical under --dry-run.
    assert_eq!(std::fs::read(&slot_v1).unwrap(), v1_bytes);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dry_run_fails_closed_on_unknown_and_newer_versions() {
    let dir = temp_dir("errors");
    std::fs::write(
        dir.join("save_migrations.json"),
        r#"[{"from":1,"to":2,"ops":[{"op":"set_default","field":"x","value":0}]}]"#,
    )
    .unwrap();
    let newer = dir.join("newer.json");
    std::fs::write(&newer, r#"{"version":9,"data":{}}"#).unwrap();

    let out = Command::new(mp())
        .args([
            "save",
            "migrate",
            newer.to_str().unwrap(),
            "--dry-run",
            "--target",
            "2",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(val["ok"], false);
    let err = val["slots"][0]["error"].as_str().unwrap_or("");
    assert!(err.contains("NewerThanBuild"), "{err}");
    assert!(err.contains("[1, 2]"), "{err}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dry_run_validates_data_field_duplicates_and_32_step_boundary() {
    // 1. Missing `data` field
    let dir_data = temp_dir("missing-data");
    let bad = dir_data.join("slot.json");
    std::fs::write(&bad, r#"{"version":1}"#).unwrap();
    let out = Command::new(mp())
        .args([
            "save",
            "migrate",
            bad.to_str().unwrap(),
            "--dry-run",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("data"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let _ = std::fs::remove_dir_all(&dir_data);

    // 2. Duplicate `from` source
    let dir_dup = temp_dir("dup-from");
    std::fs::write(
        dir_dup.join("save_migrations.json"),
        r#"[{"from":1,"to":2,"ops":[]},{"from":1,"to":3,"ops":[]}]"#,
    )
    .unwrap();
    std::fs::write(dir_dup.join("slot.json"), r#"{"version":1,"data":{}}"#).unwrap();
    let out2 = Command::new(mp())
        .args([
            "save",
            "migrate",
            dir_dup.to_str().unwrap(),
            "--dry-run",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out2.stdout).contains("DuplicateFrom"),
        "{}",
        String::from_utf8_lossy(&out2.stdout)
    );
    let _ = std::fs::remove_dir_all(&dir_dup);

    // 3. Exact 32-step chain arriving on step 32 succeeds
    let dir_32 = temp_dir("chain-32");
    let steps: Vec<String> = (1..=32)
        .map(|i| format!(r#"{{"from":{i},"to":{},"ops":[]}}"#, i + 1))
        .collect();
    std::fs::write(
        dir_32.join("save_migrations.json"),
        format!("[{}]", steps.join(",")),
    )
    .unwrap();
    std::fs::write(dir_32.join("slot.json"), r#"{"version":1,"data":{}}"#).unwrap();
    let out3 = Command::new(mp())
        .args([
            "save",
            "migrate",
            dir_32.to_str().unwrap(),
            "--dry-run",
            "--target",
            "33",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out3.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out3.stdout)
    );
    let val: serde_json::Value = serde_json::from_slice(&out3.stdout).unwrap();
    assert_eq!(val["ok"], true);
    assert_eq!(val["slots"][0]["chain"].as_array().unwrap().len(), 32);
    let _ = std::fs::remove_dir_all(&dir_32);

    // 4. Oversized migration table (33 steps) fails with TooManyHops
    let dir_33 = temp_dir("chain-33");
    let steps_33: Vec<String> = (1..=33)
        .map(|i| format!(r#"{{"from":{i},"to":{},"ops":[]}}"#, i + 1))
        .collect();
    std::fs::write(
        dir_33.join("save_migrations.json"),
        format!("[{}]", steps_33.join(",")),
    )
    .unwrap();
    std::fs::write(dir_33.join("slot.json"), r#"{"version":1,"data":{}}"#).unwrap();
    let out4 = Command::new(mp())
        .args([
            "save",
            "migrate",
            dir_33.to_str().unwrap(),
            "--dry-run",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out4.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out4.stdout).contains("TooManyHops"),
        "{}",
        String::from_utf8_lossy(&out4.stdout)
    );
    let _ = std::fs::remove_dir_all(&dir_33);
}
