//! Integration tests for `mp playtest` (`won | lost | stuck | running`).

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-playtest-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn base_scene(name: &str, ui_text: Option<&str>) -> String {
    let ui_block = match ui_text {
        Some(text) => format!(
            r#","ui":{{"root":{{"type":"stack","direction":"column","padding":[24,24,24,24],"children":[{{"type":"text","name":"status_label","text":"{text}","size":28,"width":240,"height":48}}]}}}}"#
        ),
        None => String::new(),
    };
    format!(
        r#"{{"version":1,"name":"{name}","canvas":{{"width":240,"height":320,"background":[0.05,0.07,0.12,1.0]}},"root_entities":[{{"id":1,"name":"player","components":{{"Transform":{{"x":120.0,"y":160.0}},"ShapeSdf":{{"shape":"circle","size":[48.0,48.0],"fill":[0.2,0.8,1.0,1.0]}}}}}}]{ui_block}}}"#
    )
}

#[test]
fn playtest_classifies_won_lost_stuck_and_running_with_diagnostic_png() {
    let dir = temp_dir("outcomes");

    // 1. won -> exit 0 at tick 1
    let won_scene = dir.join("won.scene.json");
    let won_png = dir.join("won.png");
    std::fs::write(&won_scene, base_scene("won_case", Some("You Win!"))).unwrap();
    let won_out = Command::new(mp())
        .args([
            "playtest",
            won_scene.to_str().unwrap(),
            "--ticks",
            "20",
            "--seed",
            "42",
            "--stuck-window",
            "5",
            "--out",
            won_png.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        won_out.status.code(),
        Some(0),
        "won stderr: {}",
        String::from_utf8_lossy(&won_out.stderr)
    );
    assert!(won_out.stdout.len() <= 32 * 1024);
    let won: serde_json::Value = serde_json::from_slice(&won_out.stdout).unwrap();
    assert_eq!(won["ok"], true);
    assert_eq!(won["command"], "playtest");
    assert_eq!(won["outcome"], "won");
    assert_eq!(won["tick"], 1);
    assert_eq!(won["state_hash"].as_str().unwrap().len(), 16);
    assert!(won_png.is_file() && std::fs::metadata(&won_png).unwrap().len() > 0);

    // 2. lost -> exit 3 at tick 1
    let lost_scene = dir.join("lost.scene.json");
    let lost_png = dir.join("lost.png");
    std::fs::write(&lost_scene, base_scene("lost_case", Some("Game Over"))).unwrap();
    let lost_out = Command::new(mp())
        .args([
            "playtest",
            lost_scene.to_str().unwrap(),
            "--ticks",
            "20",
            "--seed",
            "42",
            "--stuck-window",
            "5",
            "--out",
            lost_png.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        lost_out.status.code(),
        Some(3),
        "lost stdout: {}",
        String::from_utf8_lossy(&lost_out.stdout)
    );
    let lost: serde_json::Value = serde_json::from_slice(&lost_out.stdout).unwrap();
    assert_eq!(lost["ok"], false);
    assert_eq!(lost["exit_code"], 3);
    assert_eq!(lost["outcome"], "lost");
    assert_eq!(lost["tick"], 1);
    assert!(lost_png.is_file() && std::fs::metadata(&lost_png).unwrap().len() > 0);

    // 3. stuck -> exit 3 at tick == stuck_window
    let static_scene = dir.join("static.scene.json");
    let stuck_png = dir.join("stuck.png");
    std::fs::write(&static_scene, base_scene("static_case", None)).unwrap();
    let stuck_out = Command::new(mp())
        .args([
            "playtest",
            static_scene.to_str().unwrap(),
            "--ticks",
            "20",
            "--seed",
            "42",
            "--stuck-window",
            "5",
            "--out",
            stuck_png.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(stuck_out.status.code(), Some(3));
    let stuck: serde_json::Value = serde_json::from_slice(&stuck_out.stdout).unwrap();
    assert_eq!(stuck["ok"], false);
    assert_eq!(stuck["outcome"], "stuck");
    assert_eq!(stuck["tick"], 5);
    assert_eq!(stuck["tracked_entity"]["id"], 1);
    assert_eq!(stuck["tracked_entity"]["name"], "player");
    assert_eq!(stuck["tracked_entity"]["stuck_ticks"], 5);
    assert!(stuck_png.is_file() && std::fs::metadata(&stuck_png).unwrap().len() > 0);

    // 4. running -> exit 0 at tick == max_ticks, matching mp sim state_hash
    let run_png = dir.join("running.png");
    let run_out = Command::new(mp())
        .args([
            "playtest",
            static_scene.to_str().unwrap(),
            "--ticks",
            "4",
            "--seed",
            "42",
            "--stuck-window",
            "50",
            "--out",
            run_png.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(run_out.status.code(), Some(0));
    let run: serde_json::Value = serde_json::from_slice(&run_out.stdout).unwrap();
    assert_eq!(run["ok"], true);
    assert_eq!(run["outcome"], "running");
    assert_eq!(run["tick"], 4);
    assert!(run_png.is_file() && std::fs::metadata(&run_png).unwrap().len() > 0);

    let sim_out = Command::new(mp())
        .args([
            "sim",
            static_scene.to_str().unwrap(),
            "--ticks",
            "4",
            "--seed",
            "42",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(sim_out.status.code(), Some(0));
    let sim: serde_json::Value = serde_json::from_slice(&sim_out.stdout).unwrap();
    assert_eq!(run["state_hash"], sim["state_hash"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playtest_rejects_zero_stuck_window() {
    let dir = temp_dir("bad-window");
    let scene = dir.join("s.scene.json");
    std::fs::write(&scene, base_scene("s", None)).unwrap();
    let out = Command::new(mp())
        .args([
            "playtest",
            scene.to_str().unwrap(),
            "--stuck-window",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], false);
    assert_eq!(json["exit_code"], 1);
    let _ = std::fs::remove_dir_all(&dir);
}
