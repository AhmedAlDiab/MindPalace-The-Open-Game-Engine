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
fn playtest_non_spatial_bypasses_tracking_and_uses_payload_stagnation() {
    let dir = temp_dir("non-spatial");
    let scene = dir.join("ui.scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"cards","canvas":{"width":240,"height":320,"background":[0.05,0.07,0.12,1.0]},"root_entities":[{"id":1,"name":"panel","components":{"Transform":{"x":120.0,"y":160.0},"ShapeSdf":{"shape":"rounded_rect","size":[120.0,80.0],"fill":[0.2,0.8,1.0,1.0]}}}],"ui":{"root":{"type":"stack","direction":"column","padding":[24,24,24,24],"children":[{"type":"text","name":"status_label","text":"Turn 1","size":28,"width":240,"height":48}]}}}"#,
    )
    .unwrap();
    let running = Command::new(mp())
        .args([
            "playtest",
            scene.to_str().unwrap(),
            "--non-spatial",
            "--entity",
            "ghost",
            "--ticks",
            "3",
            "--stuck-window",
            "5",
            "--out",
            dir.join("running.png").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        running.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&running.stdout)
    );
    let run_json: serde_json::Value = serde_json::from_slice(&running.stdout).unwrap();
    assert_eq!(run_json["outcome"], "running");
    assert!(run_json["tracked_entity"].is_null());
    assert_eq!(run_json["reason"], "completed max ticks");

    let stuck = Command::new(mp())
        .args([
            "playtest",
            scene.to_str().unwrap(),
            "--non-spatial",
            "--entity",
            "ghost",
            "--ticks",
            "10",
            "--stuck-window",
            "4",
            "--out",
            dir.join("stuck.png").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(stuck.status.code(), Some(3));
    let stuck_json: serde_json::Value = serde_json::from_slice(&stuck.stdout).unwrap();
    assert_eq!(stuck_json["outcome"], "stuck");
    assert_eq!(stuck_json["stuck_kind"], "no_progress");
    assert_eq!(stuck_json["tick"], 4);
    assert!(stuck_json["tracked_entity"].is_null());
    let reason = stuck_json["stagnation_reason"].as_str().unwrap();
    assert!(reason.contains("non-spatial"), "{reason}");
    assert!(!reason.contains("state_hash"), "{reason}");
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

#[test]
fn playtest_from_tick_and_snapshot_stuck_kinds_and_validate_actions() {
    let dir = temp_dir("c2");
    let scene = dir.join("p.scene.json");
    std::fs::write(&scene, base_scene("p", None)).unwrap();

    // 1. mp validate rejects undefined held action with UNKNOWN_ACTION
    let bad_input = dir.join("bad.input.json");
    std::fs::write(
        &bad_input,
        r#"{"events":[],"held":[{"start_tick":1,"end_tick":10,"action":"fly_to_moon"}]}"#,
    )
    .unwrap();
    let v_bad = Command::new(mp())
        .args(["validate", bad_input.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(v_bad.status.code(), Some(1));
    let v_json: serde_json::Value = serde_json::from_slice(&v_bad.stdout).unwrap();
    assert_eq!(v_json["error_code"], "UNKNOWN_ACTION");

    // 2. Stalling fixture with held input -> stuck_kind == "blocked", exit 3
    let hold_input = dir.join("hold.input.json");
    std::fs::write(
        &hold_input,
        r#"{"stuck_window":4,"stuck_threshold_px":1.0,"held":[{"start_tick":1,"end_tick":20,"action":"move_right"}]}"#,
    )
    .unwrap();
    let stalled = Command::new(mp())
        .args([
            "playtest",
            scene.to_str().unwrap(),
            "--input",
            hold_input.to_str().unwrap(),
            "--ticks",
            "10",
            "--out",
            dir.join("stalled.png").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(stalled.status.code(), Some(3));
    let s_json: serde_json::Value = serde_json::from_slice(&stalled.stdout).unwrap();
    assert_eq!(s_json["outcome"], "stuck");
    assert_eq!(s_json["stuck_kind"], "blocked");
    assert_eq!(s_json["tick"], 4);

    // 3. --from <tick> advances before oracle window
    let from_tick = Command::new(mp())
        .args([
            "playtest",
            scene.to_str().unwrap(),
            "--from",
            "10",
            "--ticks",
            "3",
            "--stuck-window",
            "20",
            "--out",
            dir.join("from_tick.png").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(from_tick.status.code(), Some(0));
    let ft_json: serde_json::Value = serde_json::from_slice(&from_tick.stdout).unwrap();
    assert_eq!(ft_json["outcome"], "running");
    assert_eq!(ft_json["tick"], 13);

    // 4. --from <snapshot.json> with out-of-bounds player -> stuck_kind == "unreachable"
    let oob_scene = dir.join("oob.scene.json");
    std::fs::write(
        &oob_scene,
        r#"{"version":1,"name":"oob","canvas":{"width":240,"height":320,"background":[0.05,0.07,0.12,1.0]},"root_entities":[{"id":1,"name":"player","components":{"Transform":{"x":120.0,"y":160.0},"ShapeSdf":{"shape":"circle","size":[40.0,40.0],"fill":[0.2,0.8,1.0,1.0]}}},{"id":2,"name":"landmark","components":{"Transform":{"x":120.0,"y":60.0},"ShapeSdf":{"shape":"circle","size":[30.0,30.0],"fill":[1.0,0.4,0.2,1.0]}}}]}"#,
    )
    .unwrap();
    let snap = dir.join("oob.json");
    std::fs::write(
        &snap,
        r#"{"tick":0,"time_seconds":0.0,"state_hash":"0000000000000000","entities":[{"id":1,"name":"player","components":{"Transform":{"x":-50.0,"y":160.0}}}]}"#,
    )
    .unwrap();
    let oob = Command::new(mp())
        .args([
            "playtest",
            oob_scene.to_str().unwrap(),
            "--from",
            snap.to_str().unwrap(),
            "--ticks",
            "5",
            "--out",
            dir.join("oob.png").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(oob.status.code(), Some(3));
    let oob_json: serde_json::Value = serde_json::from_slice(&oob.stdout).unwrap();
    assert_eq!(oob_json["outcome"], "stuck");
    assert_eq!(oob_json["stuck_kind"], "unreachable");

    // 5. Slow-moving fixture clears threshold (tweens 2 px over 5 ticks >= 1.0 px)
    let moving_scene = dir.join("moving.scene.json");
    std::fs::write(
        &moving_scene,
        r#"{"version":1,"name":"mv","canvas":{"width":240,"height":320,"background":[0.05,0.07,0.12,1.0]},"root_entities":[{"id":1,"name":"player","components":{"Transform":{"x":100.0,"y":160.0},"ShapeSdf":{"shape":"circle","size":[40.0,40.0],"fill":[0.2,0.8,1.0,1.0]}}}],"tweens":[{"entity":1,"property":"position","from":[100.0,160.0,0.0,0.0],"to":[140.0,160.0,0.0,0.0],"seconds":1.0,"easing":"linear"}]}"#,
    )
    .unwrap();
    let slow = Command::new(mp())
        .args([
            "playtest",
            moving_scene.to_str().unwrap(),
            "--ticks",
            "10",
            "--stuck-window",
            "4",
            "--out",
            dir.join("slow.png").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        slow.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&slow.stdout)
    );
    let slow_json: serde_json::Value = serde_json::from_slice(&slow.stdout).unwrap();
    assert_eq!(slow_json["outcome"], "running");
    assert!(slow_json["stuck_kind"].is_null());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn replay_applies_held_actions_per_tick() {
    let scene: mp_schema::Scene = serde_json::from_str(&base_scene("held_rt", None)).unwrap();
    let mut app = mp_runtime::GameApp::from_scene(scene, 42).unwrap();
    fn move_on_hold(app: &mut mp_runtime::GameApp) {
        if app.is_action_held("move_right")
            && let Ok(mut tf) = app
                .world_mut()
                .get::<&mut mp_schema::Transform>(mp_core::StableId::new(1))
        {
            tf.x += 5.0;
        }
    }
    app.add_fixed_system(mp_runtime::FixedStage::Update, move_on_hold);
    let script: mp_runtime::InputScript = serde_json::from_str(
        r#"{"events":[],"held":[{"start_tick":1,"end_tick":4,"action":"move_right"}]}"#,
    )
    .unwrap();
    mp_runtime::replay::run_replay(&mut app, Some(script), 5);
    let tf = app
        .world()
        .get::<&mp_schema::Transform>(mp_core::StableId::new(1))
        .unwrap();
    assert_eq!(tf.x, 140.0);
}

#[test]
fn playtest_project_root_from_snapshot_tick_and_unresolved_entity_reason() {
    let dir = temp_dir("c4");
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    let scene_path = dir.join("scenes/game.scene.json");
    std::fs::write(&scene_path, base_scene("proj", None)).unwrap();
    std::fs::write(
        dir.join("mindpalace.toml"),
        "[project]\nname = \"proj\"\nmain_scene = \"scenes/game.scene.json\"\n",
    )
    .unwrap();

    // 1. Open project root directory directly + --from snapshot restores tick
    let snap = dir.join("snap.json");
    std::fs::write(
        &snap,
        r#"{"tick":15,"time_seconds":0.25,"state_hash":"0000000000000000","entities":[{"id":1,"name":"player","components":{"Transform":{"x":80.0,"y":120.0}}}]}"#,
    )
    .unwrap();
    let out = Command::new(mp())
        .args([
            "playtest",
            dir.to_str().unwrap(),
            "--from",
            snap.to_str().unwrap(),
            "--ticks",
            "3",
            "--stuck-window",
            "10",
            "--out",
            dir.join("root.png").to_str().unwrap(),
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
    assert_eq!(val["outcome"], "running");
    assert_eq!(val["tick"], 18);
    assert_eq!(
        val["tracked_entity"]["position"],
        serde_json::json!([80.0, 120.0])
    );
    assert_eq!(val["tracked_entity"]["stuck_ticks"], 3);

    // 2. Unresolved explicit --entity reports disabled reason when ticks < stuck_window
    let missing_run = Command::new(mp())
        .args([
            "playtest",
            dir.to_str().unwrap(),
            "--entity",
            "ghost",
            "--ticks",
            "2",
            "--stuck-window",
            "10",
            "--out",
            dir.join("ghost_run.png").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(missing_run.status.code(), Some(0));
    let gr: serde_json::Value = serde_json::from_slice(&missing_run.stdout).unwrap();
    assert_eq!(gr["outcome"], "running");
    assert!(
        gr["reason"]
            .as_str()
            .unwrap()
            .contains("stuck tracking disabled"),
        "{gr}"
    );

    // 3. Unresolved explicit --entity becomes stuck/unreachable at stuck_window
    let missing_stuck = Command::new(mp())
        .args([
            "playtest",
            dir.to_str().unwrap(),
            "--entity",
            "ghost",
            "--ticks",
            "10",
            "--stuck-window",
            "3",
            "--out",
            dir.join("ghost_stuck.png").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(missing_stuck.status.code(), Some(3));
    let gs: serde_json::Value = serde_json::from_slice(&missing_stuck.stdout).unwrap();
    assert_eq!(gs["outcome"], "stuck");
    assert_eq!(gs["stuck_kind"], "unreachable");
    assert!(gs["reason"].as_str().unwrap().contains("ghost"), "{gs}");

    let _ = std::fs::remove_dir_all(&dir);
}
