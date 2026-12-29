//! Integration tests for `mp snap --debug-overlay` and `mp snap --gif`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir(label: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-{label}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create fixture dir");
    dir
}

fn write_scene(dir: &std::path::Path) -> PathBuf {
    let scene = dir.join("scene.json");
    std::fs::write(
        &scene,
        r#"{
  "version": 1,
  "name": "overlay_gif_test",
  "canvas": { "width": 160, "height": 240, "background": [0.06, 0.08, 0.12, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [12, 12, 12, 12],
      "gap": 8,
      "children": [
        { "name": "play_btn", "type": "button", "label": "Play", "width": 80, "height": 32 }
      ]
    }
  },
  "root_entities": [
    {
      "id": 1,
      "name": "hero",
      "components": {
        "Transform": { "x": 80.0, "y": 140.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [36.0, 36.0], "corner_radius": 6.0, "fill": [0.95, 0.35, 0.2, 1.0] },
        "Collider2d": { "shape": { "Aabb": { "half_extents": [18.0, 18.0] } } }
      }
    }
  ]
}"#,
    )
    .expect("write scene");
    scene
}

#[test]
fn snap_debug_overlay_changes_pixels_preserves_state_hash_and_rejects_unknown() {
    let dir = fixture_dir("snap-overlay");
    let scene = write_scene(&dir);
    let plain_png = dir.join("plain.png");
    let overlay_a = dir.join("overlay_a.png");
    let overlay_b = dir.join("overlay_b.png");

    let plain = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--width",
            "160",
            "--height",
            "240",
            "--out",
            plain_png.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run plain snap");
    assert_eq!(plain.status.code(), Some(0), "{plain:?}");
    let plain_json: serde_json::Value = serde_json::from_slice(&plain.stdout).unwrap();

    let run_overlay = |out: &PathBuf| {
        Command::new(mp())
            .args([
                "snap",
                "--scene",
                scene.to_str().unwrap(),
                "--width",
                "160",
                "--height",
                "240",
                "--debug-overlay",
                "bounds,colliders,ui",
                "--out",
                out.to_str().unwrap(),
                "--json",
            ])
            .output()
            .expect("run overlay snap")
    };
    let oa = run_overlay(&overlay_a);
    let ob = run_overlay(&overlay_b);
    assert_eq!(oa.status.code(), Some(0), "{oa:?}");
    assert_eq!(ob.status.code(), Some(0), "{ob:?}");
    assert!(oa.stdout.len() < 16_384, "json exceeded 16 KB");

    let oa_json: serde_json::Value = serde_json::from_slice(&oa.stdout).unwrap();
    assert_eq!(oa_json["state_hash"], plain_json["state_hash"]);
    assert_eq!(
        oa_json["overlay_layers"],
        serde_json::json!(["bounds", "colliders", "ui"])
    );
    assert!(oa_json["overlay_counts"]["bounds"].as_u64().unwrap() >= 1);
    assert!(oa_json["overlay_counts"]["colliders"].as_u64().unwrap() >= 1);
    assert!(oa_json["overlay_counts"]["ui"].as_u64().unwrap() >= 1);
    assert!(oa_json["overlay_counts"]["pixels_drawn"].as_u64().unwrap() > 0);

    let plain_bytes = std::fs::read(&plain_png).unwrap();
    let oa_bytes = std::fs::read(&overlay_a).unwrap();
    let ob_bytes = std::fs::read(&overlay_b).unwrap();
    assert_ne!(plain_bytes, oa_bytes, "overlay must modify output pixels");
    assert_eq!(oa_bytes, ob_bytes, "overlay must be deterministic");

    let bad = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--debug-overlay",
            "bogus",
            "--json",
        ])
        .output()
        .expect("run unknown overlay");
    assert_eq!(bad.status.code(), Some(1), "{bad:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snap_gif_writes_deterministic_gif89a_and_rejects_conflicts() {
    let dir = fixture_dir("snap-gif");
    let scene = write_scene(&dir);
    let gif_a = dir.join("anim_a.gif");
    let gif_b = dir.join("anim_b.gif");

    let run_gif = |out: &PathBuf| {
        Command::new(mp())
            .args([
                "snap",
                "--scene",
                scene.to_str().unwrap(),
                "--gif",
                "--count",
                "3",
                "--step",
                "2",
                "--delay-ms",
                "80",
                "--width",
                "80",
                "--height",
                "120",
                "--out",
                out.to_str().unwrap(),
                "--json",
            ])
            .output()
            .expect("run snap --gif")
    };
    let a = run_gif(&gif_a);
    let b = run_gif(&gif_b);
    assert_eq!(a.status.code(), Some(0), "{a:?}");
    assert_eq!(b.status.code(), Some(0), "{b:?}");
    assert!(a.stdout.len() < 16_384, "gif json exceeded 16 KB");

    let json: serde_json::Value = serde_json::from_slice(&a.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["mode"], "gif");
    assert_eq!(json["width"], 80);
    assert_eq!(json["height"], 120);
    assert_eq!(json["frames"].as_array().unwrap().len(), 3);
    assert!(json["frames"][0]["state_hash"].as_str().is_some());

    let bytes_a = std::fs::read(&gif_a).unwrap();
    let bytes_b = std::fs::read(&gif_b).unwrap();
    assert_eq!(bytes_a, bytes_b, "gif output must be deterministic");
    assert_eq!(json["bytes"].as_u64(), Some(bytes_a.len() as u64));
    assert!(bytes_a.len() > 800, "multi-frame gif too small");
    assert_eq!(&bytes_a[..6], b"GIF89a");
    assert_eq!(bytes_a.last().copied(), Some(0x3B));
    assert!(bytes_a.windows(11).any(|w| w == b"NETSCAPE2.0"));

    let conflict = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--gif",
            "--filmstrip",
        ])
        .output()
        .expect("run conflicting flags");
    assert!(!conflict.status.success());

    for mode in ["--gif", "--filmstrip"] {
        let tick_conflict = Command::new(mp())
            .args([
                "snap",
                "--scene",
                scene.to_str().unwrap(),
                mode,
                "--tick",
                "5",
            ])
            .output()
            .expect("run tick conflict");
        assert!(
            !tick_conflict.status.success(),
            "{mode} --tick must conflict"
        );
    }

    let strip_overlay = dir.join("strip_overlay.png");
    let so = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--filmstrip",
            "--count",
            "2",
            "--step",
            "2",
            "--width",
            "80",
            "--height",
            "120",
            "--debug-overlay",
            "bounds,ui",
            "--out",
            strip_overlay.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run filmstrip overlay");
    assert_eq!(so.status.code(), Some(0), "{so:?}");
    let so_json: serde_json::Value = serde_json::from_slice(&so.stdout).unwrap();
    assert_eq!(
        so_json["overlay_layers"],
        serde_json::json!(["bounds", "ui"])
    );

    let _ = std::fs::remove_dir_all(&dir);
}
