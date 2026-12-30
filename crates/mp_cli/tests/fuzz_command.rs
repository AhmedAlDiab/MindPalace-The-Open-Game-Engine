use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-fuzz-{}-{tag}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

fn parse_json(bytes: &[u8]) -> serde_json::Value {
    let text = String::from_utf8(bytes.to_vec()).expect("utf8 stdout");
    serde_json::from_str(text.trim()).unwrap_or_else(|e| panic!("bad json ({e}): {text:?}"))
}

fn clean_scene() -> &'static str {
    r#"{
  "version": 1,
  "name": "fuzz_clean",
  "canvas": { "width": 400, "height": 600, "background": [0.05, 0.05, 0.08, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [16, 16, 16, 16],
      "children": [
        { "name": "play", "type": "button", "label": "Play", "width": 160, "height": 64 }
      ]
    }
  },
  "root_entities": [
    {
      "id": 1,
      "name": "hero",
      "components": {
        "Transform": { "x": 200.0, "y": 300.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [40.0, 40.0], "corner_radius": 6.0, "fill": [1.0, 0.5, 0.2, 1.0] }
      }
    }
  ]
}"#
}

fn stuck_modal_scene() -> &'static str {
    r#"{
  "version": 1,
  "name": "fuzz_modal",
  "canvas": { "width": 400, "height": 600, "background": [0.05, 0.05, 0.08, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "children": [
        {
          "name": "lock_modal",
          "type": "modal",
          "open": true,
          "children": [
            { "name": "ok_btn", "type": "button", "label": "OK", "width": 120, "height": 48 }
          ]
        }
      ]
    }
  },
  "root_entities": []
}"#
}

#[test]
fn fuzz_clean_scene_is_deterministic_and_exits_zero() {
    let dir = fixture_dir("clean");
    let scene = dir.join("scene.json");
    std::fs::write(&scene, clean_scene()).unwrap();
    let args = [
        "fuzz",
        scene.to_str().unwrap(),
        "--ticks",
        "120",
        "--seed",
        "77",
        "--json",
    ];
    let a = Command::new(mp()).args(args).output().unwrap();
    let b = Command::new(mp()).args(args).output().unwrap();
    assert_eq!(a.status.code(), Some(0));
    assert_eq!(a.stdout, b.stdout);
    let json = parse_json(&a.stdout);
    assert_eq!(json["ok"], true);
    assert!(json["fault"].is_null());
    assert_eq!(json["ticks_run"], 120);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn fuzz_detects_stuck_modal_writes_repro_and_replays_cleanly() {
    let dir = fixture_dir("modal");
    let scene = dir.join("scene.json");
    let repro = dir.join("repro.json");
    std::fs::write(&scene, stuck_modal_scene()).unwrap();
    let out = Command::new(mp())
        .args([
            "fuzz",
            scene.to_str().unwrap(),
            "--ticks",
            "50",
            "--seed",
            "42",
            "--max-modal-stall",
            "5",
            "--repro-out",
            repro.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    let json = parse_json(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{json}");
    assert_eq!(json["ok"], false);
    assert_eq!(json["fault"]["kind"], "stuck_modal");
    assert!(repro.is_file());
    let script: mp_runtime::InputScript =
        serde_json::from_str(&std::fs::read_to_string(&repro).unwrap()).unwrap();
    assert!(script.events.is_empty());
    let sim = Command::new(mp())
        .args([
            "sim",
            scene.to_str().unwrap(),
            "--ticks",
            "10",
            "--input",
            repro.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(sim.status.code(), Some(0));

    // Re-running `mp fuzz` with the same --max-modal-stall reproduces the exact same fault.
    let rerun = Command::new(mp())
        .args([
            "fuzz",
            scene.to_str().unwrap(),
            "--ticks",
            "50",
            "--seed",
            "42",
            "--max-modal-stall",
            "5",
            "--json",
        ])
        .output()
        .unwrap();
    let rerun_json = parse_json(&rerun.stdout);
    assert_eq!(rerun.status.code(), Some(1), "{rerun_json}");
    assert_eq!(rerun_json["ok"], false);
    assert_eq!(rerun_json["fault"]["kind"], json["fault"]["kind"]);
    assert_eq!(rerun_json["fault"]["tick"], json["fault"]["tick"]);

    // Replay the written repro InputScript directly and confirm the modal remains open for 5 ticks.
    let parsed_scene: mp_schema::Scene = serde_json::from_str(stuck_modal_scene()).unwrap();
    let mut app = mp_runtime::GameApp::from_scene(parsed_scene, 42).unwrap();
    let mut ui_tree = None;
    mp_runtime::replay::run_replay(&mut app, Some(script), 5);
    app.present_headless_ui(&mut ui_tree);
    assert!(
        ui_tree.expect("ui tree").has_open_modal(),
        "repro script must keep the modal stalled open"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn fuzz_rejects_ticks_above_max_sim_ticks() {
    let dir = fixture_dir("max-ticks");
    let scene = dir.join("scene.json");
    std::fs::write(&scene, clean_scene()).unwrap();
    let too_many = (mp_runtime::MAX_SIM_TICKS + 1).to_string();
    let out = Command::new(mp())
        .args([
            "fuzz",
            scene.to_str().unwrap(),
            "--ticks",
            &too_many,
            "--json",
        ])
        .output()
        .unwrap();
    let json = parse_json(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{json}");
    assert_eq!(json["ok"], false);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn replay_back_ticks_delivers_back_press_to_simulation() {
    let scene: mp_schema::Scene = serde_json::from_str(clean_scene()).unwrap();
    let mut app = mp_runtime::GameApp::from_scene(scene, 7).unwrap();
    app.add_fixed_system(mp_runtime::FixedStage::Update, |app| {
        if app.consume_back_press() {
            let tick = app.tick().to_string();
            app.storage_mut().set("back_tick", tick.as_bytes()).unwrap();
        }
    });
    let script: mp_runtime::InputScript = serde_json::from_str(
        r#"{"events":[],"held":[{"start_tick":3,"end_tick":3,"action":"cancel"}]}"#,
    )
    .unwrap();
    mp_runtime::replay::run_replay(&mut app, Some(script), 5);
    assert_eq!(app.storage().get("back_tick"), Some(b"3".as_slice()));
}

#[test]
fn fuzz_zero_max_modal_stall_disables_stuck_modal_detection() {
    let dir = fixture_dir("modal-disabled");
    let scene = dir.join("scene.json");
    std::fs::write(&scene, stuck_modal_scene()).unwrap();
    let out = Command::new(mp())
        .args([
            "fuzz",
            scene.to_str().unwrap(),
            "--ticks",
            "20",
            "--seed",
            "42",
            "--max-modal-stall",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    let json = parse_json(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true);
    assert!(json["fault"].is_null());
    std::fs::remove_dir_all(dir).unwrap();
}
