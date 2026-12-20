//! Deterministic whole-session agent token benchmark harness (zero LLM calls).

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-tokbench-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

fn run_step(label: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(mp()).args(args).output().expect("mp runs");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{label} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice::<serde_json::Value>(out.stdout.trim_ascii())
        .unwrap_or_else(|e| panic!("{label}: invalid JSON ({e})"));
    println!(
        "{label}: {} B (~{} tok)",
        out.stdout.len(),
        out.stdout.len() / 4
    );
    out.stdout
}

#[test]
fn reference_game_session_stays_under_token_budgets() {
    let dir = fixture_dir();
    let scene = dir.join("scene.json");
    let patch = dir.join("patch.json");
    let spec = dir.join("verify.json");
    let png_a = dir.join("a.png");
    let png_b = dir.join("b.png");
    std::fs::write(
        &scene,
        r#"{
  "version": 1,
  "name": "tok_bench",
  "canvas": { "width": 1080, "height": 2400, "background": [0.05, 0.05, 0.08, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "gap": 24,
      "children": [
        { "name": "play_btn", "type": "button", "label": "Play", "width": 300, "height": 180 },
        { "name": "opts_btn", "type": "button", "label": "Opts", "width": 300, "height": 180 }
      ]
    }
  },
  "root_entities": [
    {
      "id": 1,
      "name": "hero",
      "components": {
        "Transform": { "x": 540.0, "y": 1200.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [120.0, 120.0], "corner_radius": 10.0, "fill": [1.0, 0.4, 0.2, 1.0] }
      }
    }
  ]
}"#,
    )
    .unwrap();
    std::fs::write(
        &patch,
        r#"[{"op":"replace","path":"/name","value":"tok_bench_v2"}]"#,
    )
    .unwrap();
    std::fs::write(
        &spec,
        r#"{
  "scene": "scene.json",
  "validate": true,
  "sim": { "ticks": 10, "seed": 42, "date": "2026-01-01" },
  "queries": ["play_btn above opts_btn", "hero inside_canvas"],
  "matrix": true
}"#,
    )
    .unwrap();
    let rgba_a = vec![10u8; 40 * 40 * 4];
    let mut rgba_b = rgba_a.clone();
    rgba_b[0..4].copy_from_slice(&[255, 255, 255, 255]);
    mp_tools::write_png(&png_a, 40, 40, &rgba_a).unwrap();
    mp_tools::write_png(&png_b, 40, 40, &rgba_b).unwrap();

    let sp = scene.to_str().unwrap();
    let patch_json = r#"[{"op":"replace","path":"/name","value":"tok_bench_v2"}]"#;
    let spec_p = spec.to_str().unwrap();
    let pa = png_a.to_str().unwrap();
    let pb = png_b.to_str().unwrap();

    let mut total = 0usize;
    total += run_step("validate", &["validate", sp, "--json"]).len();
    total += run_step("scene_patch", &["scene", "patch", sp, patch_json, "--json"]).len();
    total += run_step(
        "snap_matrix",
        &["snap", "--scene", sp, "--matrix", "--json"],
    )
    .len();
    total += run_step(
        "snap_query",
        &[
            "snap",
            "--scene",
            sp,
            "--query",
            "play_btn above opts_btn",
            "--json",
        ],
    )
    .len();
    total += run_step("snap_dom", &["snap", "--scene", sp, "--dom", "--json"]).len();
    let diff = run_step(
        "snap_diff",
        &["snap", "--diff", pa, pb, "--scene", sp, "--json"],
    );
    assert!(
        diff.len() <= 512,
        "diff envelope too large: {} B",
        diff.len()
    );
    total += diff.len();
    let batch = run_step("verify_batch", &["verify", "--spec", spec_p, "--json"]);
    assert!(
        batch.len() <= 128,
        "batch envelope too large: {} B",
        batch.len()
    );
    total += batch.len();

    let approx_tokens = total / 4;
    println!("TOTAL_SESSION: {total} B (~{approx_tokens} tok)");
    assert!(total < 16_384, "session bytes {total} >= 16384");
    assert!(
        approx_tokens < 4_096,
        "session tokens {approx_tokens} >= 4096"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
