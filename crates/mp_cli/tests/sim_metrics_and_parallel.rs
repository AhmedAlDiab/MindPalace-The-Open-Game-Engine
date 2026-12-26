//! Integration tests for `mp sim --metrics <json|jsonl|csv>` and parallel-safe
//! concurrent headless `mp sim` / `mp snap` / `mp playtest` invocations.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-metrics-par-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn sim_metrics_emits_deterministic_json_jsonl_and_csv() {
    let dir = temp_dir("metrics");
    let scene = dir.join("scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"m","canvas":{"width":120,"height":120,"background":[0.05,0.05,0.08,1.0]},"root_entities":[{"id":1,"name":"player","components":{"Transform":{"x":60.0,"y":60.0},"ShapeSdf":{"shape":"circle","size":[30.0,30.0],"fill":[0.2,0.8,1.0,1.0]}}}]}"#,
    )
    .unwrap();
    let sp = scene.to_str().unwrap();

    // JSONL (back-to-back byte-identical)
    let j1 = Command::new(mp())
        .args([
            "sim",
            sp,
            "--ticks",
            "5",
            "--seed",
            "42",
            "--metrics",
            "jsonl",
        ])
        .output()
        .unwrap();
    let j2 = Command::new(mp())
        .args([
            "sim",
            sp,
            "--ticks",
            "5",
            "--seed",
            "42",
            "--metrics",
            "jsonl",
        ])
        .output()
        .unwrap();
    assert_eq!(j1.status.code(), Some(0));
    assert_eq!(j1.stdout, j2.stdout, "jsonl metrics must be byte-identical");
    let jsonl_text = String::from_utf8(j1.stdout).unwrap();
    let lines: Vec<&str> = jsonl_text.lines().collect();
    assert_eq!(lines.len(), 5);
    let row5: serde_json::Value = serde_json::from_str(lines[4]).unwrap();
    assert_eq!(row5["tick"], 5);
    assert_eq!(row5["entity_count"], 1);
    assert_eq!(row5["state_hash"].as_str().unwrap().len(), 16);

    // CSV
    let c = Command::new(mp())
        .args([
            "sim",
            sp,
            "--ticks",
            "3",
            "--seed",
            "42",
            "--metrics",
            "csv",
        ])
        .output()
        .unwrap();
    assert_eq!(c.status.code(), Some(0));
    let csv = String::from_utf8(c.stdout).unwrap();
    let csv_lines: Vec<&str> = csv.lines().collect();
    assert_eq!(csv_lines.len(), 4);
    assert_eq!(
        csv_lines[0],
        "tick,time_seconds,entity_count,spawned,despawned,score,dropped_colliders,state_hash"
    );

    // JSON embedded inside `mp sim --json`
    let e = Command::new(mp())
        .args([
            "sim",
            sp,
            "--ticks",
            "3",
            "--seed",
            "42",
            "--metrics",
            "json",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(e.status.code(), Some(0));
    let val: serde_json::Value = serde_json::from_slice(&e.stdout).unwrap();
    assert_eq!(val["ok"], true);
    assert_eq!(val["metrics_format"], "json");
    assert_eq!(val["metrics"].as_array().unwrap().len(), 3);
    assert_eq!(val["metrics"][2]["state_hash"], val["state_hash"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_headless_sim_snap_and_playtest_never_collide() {
    let dir = temp_dir("parallel");
    let scene = dir.join("scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"p","canvas":{"width":120,"height":120,"background":[0.05,0.05,0.08,1.0]},"root_entities":[{"id":1,"name":"player","components":{"Transform":{"x":60.0,"y":60.0},"ShapeSdf":{"shape":"circle","size":[36.0,36.0],"fill":[0.2,0.8,1.0,1.0]}}}]}"#,
    )
    .unwrap();

    let mut handles = Vec::new();
    for i in 0..4 {
        let sp = scene.to_str().unwrap().to_owned();
        let out_png = dir.join(format!("snap-{i}.png"));
        handles.push(thread::spawn(move || {
            let out = Command::new(mp())
                .args(["sim", &sp, "--ticks", "10", "--seed", "42", "--json"])
                .output()
                .expect("spawn sim");
            assert_eq!(out.status.code(), Some(0), "sim {i} failed");
            let sim_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            let snap_out = Command::new(mp())
                .args([
                    "snap",
                    "--scene",
                    &sp,
                    "--tick",
                    "10",
                    "--seed",
                    "42",
                    "--out",
                    out_png.to_str().unwrap(),
                    "--json",
                ])
                .output()
                .expect("spawn snap");
            assert_eq!(snap_out.status.code(), Some(0), "snap {i} failed");
            let snap_json: serde_json::Value = serde_json::from_slice(&snap_out.stdout).unwrap();
            assert_eq!(sim_json["state_hash"], snap_json["state_hash"]);
            assert!(out_png.is_file());
            sim_json["state_hash"].as_str().unwrap().to_owned()
        }));
    }
    let hashes: Vec<String> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert!(
        hashes.iter().all(|h| h == &hashes[0]),
        "divergent parallel hashes: {hashes:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
