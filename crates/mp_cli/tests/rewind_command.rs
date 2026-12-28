//! Integration tests for `mp rewind` deterministic tick-window scrubber.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mp_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mp"))
}

fn run_mp(args: &[&str]) -> Output {
    Command::new(mp_bin())
        .args(args)
        .output()
        .expect("spawn mp")
}

fn write_moving_scene(root: &Path) -> PathBuf {
    let scenes = root.join("scenes");
    fs::create_dir_all(&scenes).expect("create scenes dir");
    let manifest = r#"[project]
name = "rewind-demo"
main_scene = "scenes/main.scene.json"

[sim]
default_seed = 42
"#;
    fs::write(root.join("mindpalace.toml"), manifest).expect("write manifest");
    let scene = r##"{
  "version": 1,
  "name": "rewind-demo",
  "demo_motion": true,
  "canvas": { "width": 160, "height": 120 },
  "root_entities": [
    {
      "id": 1,
      "name": "mover",
      "components": {
        "Transform": { "x": 10.0, "y": 20.0, "rot": 0.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [16.0, 16.0], "corner_radius": 2.0, "fill": [0.27, 0.8, 1.0, 1.0] }
      }
    },
    {
      "id": 2,
      "name": "static_box",
      "components": {
        "Transform": { "x": 80.0, "y": 60.0, "rot": 0.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [20.0, 20.0], "corner_radius": 2.0, "fill": [1.0, 0.67, 0.13, 1.0] }
      }
    }
  ]
}
"##;
    let scene_path = scenes.join("main.scene.json");
    fs::write(&scene_path, scene).expect("write scene");
    scene_path
}

fn parse_json(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "invalid JSON stdout ({e}):\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

#[test]
fn rewind_emits_deterministic_window_watch_and_snap() {
    let dir = TempDir::new("mp-rewind");
    let scene = write_moving_scene(dir.path());
    let scene_s = scene.to_str().expect("utf8 scene");

    let run_a = run_mp(&[
        "rewind", scene_s, "--at", "5", "--window", "4", "--step", "1", "--json",
    ]);
    let run_b = run_mp(&[
        "rewind", scene_s, "--at", "5", "--window", "4", "--step", "1", "--json",
    ]);
    assert_eq!(
        run_a.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run_a.stdout),
        String::from_utf8_lossy(&run_a.stderr)
    );
    assert_eq!(run_b.status.code(), Some(0));
    assert_eq!(
        run_a.stdout, run_b.stdout,
        "rewind JSON must be deterministic"
    );
    assert!(
        run_a.stdout.len() <= 16_384,
        "rewind JSON exceeded 16 KB: {} B",
        run_a.stdout.len()
    );

    let json = parse_json(&run_a);
    assert_eq!(json["ok"], true);
    assert_eq!(json["target_tick"], 5);
    assert_eq!(json["window"], 4);
    assert_eq!(json["step"], 1);
    assert_eq!(json["seed"], 42);

    let frames = json["frames"].as_array().expect("frames array");
    assert_eq!(frames.len(), 4);
    let ticks: Vec<u64> = frames
        .iter()
        .map(|f| f["tick"].as_u64().expect("tick"))
        .collect();
    assert_eq!(ticks, vec![2, 3, 4, 5]);
    assert_eq!(frames[0]["changed"], false);
    assert!(
        frames.iter().skip(1).all(|f| f["changed"] == true),
        "moving scene should change on every tick"
    );
    assert!(
        frames
            .iter()
            .skip(1)
            .all(|f| !f["diff"].as_array().unwrap().is_empty()),
        "moving scene should emit non-empty diffs"
    );
    assert_eq!(json["first_change_tick"], 3);

    let watch_out = run_mp(&[
        "rewind", scene_s, "--at", "5", "--window", "3", "--watch", "mover", "--json",
    ]);
    assert_eq!(watch_out.status.code(), Some(0));
    let watch_json = parse_json(&watch_out);
    let watch_frames = watch_json["frames"].as_array().expect("watch frames");
    assert!(
        watch_frames.iter().skip(1).all(|f| f["changed"] == true),
        "watching mover must report changes"
    );
    assert!(
        watch_frames.iter().skip(1).all(|f| {
            f["diff"]
                .as_array()
                .unwrap()
                .iter()
                .all(|d| d["name"] == "mover")
        }),
        "watching mover must only emit diffs for mover"
    );
    assert_eq!(watch_json["first_change_tick"], 4);

    let miss_out = run_mp(&[
        "rewind",
        scene_s,
        "--at",
        "5",
        "--window",
        "3",
        "--watch",
        "nonexistent_entity",
        "--json",
    ]);
    assert_eq!(miss_out.status.code(), Some(0));
    let miss_json = parse_json(&miss_out);
    assert!(
        miss_json["frames"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["changed"] == false)
    );
    assert!(miss_json["first_change_tick"].is_null());

    let snap_file = dir.path().join("rewind_t5.png");
    let snap_out = run_mp(&[
        "rewind",
        scene_s,
        "--at",
        "5",
        "--window",
        "2",
        "--snap-out",
        snap_file.to_str().expect("utf8 snap"),
        "--json",
    ]);
    assert_eq!(
        snap_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&snap_out.stderr)
    );
    assert!(snap_file.exists(), "snap PNG must be written");
    let png_bytes = fs::read(&snap_file).expect("read snap png");
    assert!(
        png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "snap output must be a valid PNG"
    );
    let snap_json = parse_json(&snap_out);
    let reported = PathBuf::from(snap_json["snap_path"].as_str().expect("snap_path"));
    assert_eq!(
        fs::canonicalize(&reported).expect("canon reported"),
        fs::canonicalize(&snap_file).expect("canon expected")
    );
}

#[test]
fn rewind_rejects_invalid_flags_and_missing_scene_with_exit_2() {
    let dir = TempDir::new("mp-rewind-err");
    let scene = write_moving_scene(dir.path());
    let scene_s = scene.to_str().expect("utf8 scene");

    for bad in [
        vec!["rewind", scene_s, "--at", "5", "--window", "0", "--json"],
        vec!["rewind", scene_s, "--at", "5", "--window", "65", "--json"],
        vec!["rewind", scene_s, "--at", "5", "--step", "0", "--json"],
        vec![
            "rewind",
            dir.path().join("missing.scene.json").to_str().unwrap(),
            "--at",
            "5",
            "--json",
        ],
    ] {
        let out = run_mp(&bad);
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit 2 for {:?}, got {:?}: {}",
            bad,
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
