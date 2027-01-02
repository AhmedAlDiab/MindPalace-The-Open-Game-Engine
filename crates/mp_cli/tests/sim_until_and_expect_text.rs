//! Integration tests for `mp sim --until` and `mp snap --expect-text`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-cli-until-text-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

#[test]
fn sim_until_stops_early_runs_full_on_miss_and_rejects_malformed() {
    let dir = fixture_dir();
    let scene = dir.join("scene.json");
    std::fs::write(
        &scene,
        r#"{
            "name": "until",
            "canvas": { "width": 160, "height": 120 },
            "root_entities": [
                {
                    "id": 1,
                    "name": "player",
                    "components": {
                        "Transform": { "x": 100.0, "y": 50.0 },
                        "ShapeSdf": { "shape": "rounded_rect", "size": [20, 20] }
                    }
                }
            ]
        }"#,
    )
    .unwrap();

    // Early match on tick 1.
    let hit = Command::new(mp())
        .args([
            "sim",
            scene.to_str().unwrap(),
            "--ticks",
            "10",
            "--until",
            "player.Transform.x==100",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        hit.status.success(),
        "{}",
        String::from_utf8_lossy(&hit.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&hit.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["stopped_early"], true);
    assert_eq!(v["matched_tick"], 1);
    assert_eq!(v["tick"], 1);

    // No match runs full tick count without stopped_early.
    let miss = Command::new(mp())
        .args([
            "sim",
            scene.to_str().unwrap(),
            "--ticks",
            "5",
            "--until",
            "player.Transform.x==999",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(miss.status.success());
    let mv: serde_json::Value = serde_json::from_slice(&miss.stdout).unwrap();
    assert_eq!(mv["tick"], 5);
    assert!(mv.get("stopped_early").is_none());

    // Malformed predicate exits 1.
    let bad = Command::new(mp())
        .args([
            "sim",
            scene.to_str().unwrap(),
            "--ticks",
            "5",
            "--until",
            "not_a_predicate",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snap_expect_text_passes_and_diverges_with_exit_3() {
    let dir = fixture_dir();
    let scene = dir.join("scene.json");
    let out_png = dir.join("snap.png");
    std::fs::write(
        &scene,
        r#"{
            "name": "expect_text",
            "canvas": { "width": 160, "height": 120 },
            "root_entities": [
                {
                    "id": 1,
                    "components": {
                        "Transform": { "x": 80.0, "y": 60.0 },
                        "ShapeSdf": { "shape": "rounded_rect", "size": [40, 40], "fill": [1, 0, 0, 1] }
                    }
                }
            ],
            "ui": {
                "root": {
                    "type": "stack",
                    "children": [
                        { "type": "button", "name": "play_btn", "label": "START" }
                    ]
                }
            }
        }"#,
    )
    .unwrap();

    let ok = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--out",
            out_png.to_str().unwrap(),
            "--expect-text",
            "play_btn=START",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let ov: serde_json::Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(ov["ok"], true);
    assert_eq!(ov["text_assertions_passed"], 1);

    let fail = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--out",
            out_png.to_str().unwrap(),
            "--expect-text",
            "play_btn=RETRY",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(fail.status.code(), Some(3));
    let fv: serde_json::Value = serde_json::from_slice(&fail.stdout).unwrap();
    assert_eq!(fv["ok"], false);
    assert_eq!(fv["target"], "play_btn");
    assert_eq!(fv["expected"], "RETRY");
    assert_eq!(fv["actual"], "START");

    std::fs::write(
        dir.join("mindpalace.toml"),
        "[project]\nname = \"live-text\"\nmain_scene = \"scene.json\"\n[features]\nscripting = true\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join("scripts/main.luau"),
        "--!strict\nreturn { on_tick = function()\n    mp.ui_text(\"play_btn\", \"UPDATED\")\nend }\n",
    )
    .unwrap();
    let replay = dir.join("input.json");
    std::fs::write(&replay, r#"{"events":[]}"#).unwrap();
    for (expected, code) in [("UPDATED", 0), ("START", 3)] {
        std::fs::remove_file(&out_png).unwrap();
        let assertion = format!("play_btn={expected}");
        let output = Command::new(mp())
            .current_dir(&dir)
            .args([
                "snap",
                "--scene",
                scene.to_str().unwrap(),
                "--out",
                out_png.to_str().unwrap(),
                "--run-init",
                "--input",
                replay.to_str().unwrap(),
                "--tick",
                "1",
                "--expect-text",
                &assertion,
                "--json",
            ])
            .output()
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(code), "{value}");
        assert_eq!(value["tick"], 1);
        if code == 0 {
            assert_eq!(value["text_assertions_passed"], 1);
        } else {
            assert_eq!(value["exit_code"], 3);
            assert_eq!(value["target"], "play_btn");
            assert_eq!(value["expected"], "START");
            assert_eq!(value["actual"], "UPDATED");
        }
        let png = mp_tools::png_ops::read_png(&out_png).unwrap();
        assert_eq!((png.width, png.height), (160, 120));
    }

    // Without --run-init, --tick > 0 on a scripting project still evaluates live post-sim labels.
    for (expected, code) in [("UPDATED", 0), ("START", 3)] {
        std::fs::remove_file(&out_png).unwrap();
        let assertion = format!("play_btn={expected}");
        let output = Command::new(mp())
            .current_dir(&dir)
            .args([
                "snap",
                "--scene",
                scene.to_str().unwrap(),
                "--out",
                out_png.to_str().unwrap(),
                "--tick",
                "1",
                "--expect-text",
                &assertion,
                "--json",
            ])
            .output()
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(code), "{value}");
        assert_eq!(value["tick"], 1);
        if code == 0 {
            assert_eq!(value["text_assertions_passed"], 1);
        } else {
            assert_eq!(value["actual"], "UPDATED");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
