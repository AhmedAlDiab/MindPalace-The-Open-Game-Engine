//! Integration tests for `mp verify` numeric verification gate and `--spec` compatibility.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir(label: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-verify-it-{label}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create fixture dir");
    dir
}

fn write_scene(dir: &Path, fill: &str, btn_label: &str, btn_width: u32) -> PathBuf {
    let scene = dir.join("scene.json");
    let content = format!(
        r#"{{
  "version": 1,
  "name": "verify_test",
  "canvas": {{ "width": 540, "height": 960, "background": [0.05, 0.05, 0.08, 1.0] }},
  "ui": {{
    "root": {{
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "gap": 24,
      "children": [
        {{ "name": "play_btn", "type": "button", "label": "{btn_label}", "width": {btn_width}, "height": 120 }}
      ]
    }}
  }},
  "root_entities": [
    {{
      "id": 1,
      "name": "hero",
      "components": {{
        "Transform": {{ "x": 270.0, "y": 540.0 }},
        "ShapeSdf": {{ "shape": "rounded_rect", "size": [240.0, 240.0], "corner_radius": 20.0, "fill": {fill} }}
      }}
    }}
  ]
}}"#
    );
    std::fs::write(&scene, content).expect("write scene");
    scene
}

fn run_json(args: &[&str]) -> (i32, serde_json::Value) {
    let out = Command::new(mp()).args(args).output().expect("run mp");
    let code = out.status.code().unwrap_or(-1);
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "invalid JSON ({e})\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, value)
}

#[test]
fn verify_update_pass_mismatch_and_missing_golden() {
    let dir = fixture_dir("golden");
    let scene = write_scene(&dir, "[0.9, 0.2, 0.2, 1.0]", "Play", 280);
    let sp = scene.to_str().unwrap();

    // Missing golden -> exit 2
    let (code, missing) = run_json(&["verify", sp, "--width", "108", "--height", "192", "--json"]);
    assert_eq!(code, 2, "{missing}");
    assert_eq!(missing["ok"], false);

    // --update creates golden -> exit 0
    let (code, updated) = run_json(&[
        "verify", sp, "--width", "108", "--height", "192", "--update", "--json",
    ]);
    assert_eq!(code, 0, "{updated}");
    assert_eq!(updated["ok"], true);
    assert_eq!(updated["updated"], true);
    assert_eq!(updated["diff_pct"], 0.0);
    assert_eq!(updated["layer_mode"], "all");
    let hash_a = updated["state_hash"].as_str().unwrap().to_owned();
    let img_a = updated["image_hash"].as_str().unwrap().to_owned();
    let audio_a = updated["audio_hash"].as_str().unwrap().to_owned();
    assert_eq!(img_a.len(), 16);
    assert_eq!(audio_a.len(), 16);
    assert_eq!(updated["audio_clipped"], false);
    assert!(updated["audio_peak"].as_f64().unwrap() >= 0.0);

    // Repeat passes against golden -> exit 0
    let (code, pass) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--expect-audio-hash",
        &audio_a,
        "--json",
    ]);
    assert_eq!(code, 0, "{pass}");
    assert_eq!(pass["ok"], true);
    assert_eq!(pass["updated"], false);
    assert_eq!(pass["diff_pct"], 0.0);
    assert_eq!(pass["image_hash"], img_a);
    assert_eq!(pass["audio_hash"], audio_a);

    // Wrong --expect-audio-hash -> exit 3
    let (code, audio_fail) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--expect-audio-hash",
        "0000000000000000",
        "--json",
    ]);
    assert_eq!(code, 3, "{audio_fail}");
    assert_eq!(audio_fail["ok"], false);
    assert_eq!(audio_fail["audio_hash"], audio_a);

    // Wrong --expect-hash -> exit 3
    let (code, hash_fail) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--expect-hash",
        "0000000000000000",
        "--json",
    ]);
    assert_eq!(code, 3, "{hash_fail}");
    assert_eq!(hash_fail["ok"], false);
    assert_eq!(hash_fail["state_hash"], hash_a);

    // Change scene color -> pixel diff exceeds tolerance -> exit 3
    write_scene(&dir, "[0.1, 0.9, 0.3, 1.0]", "Play", 280);
    let (code, diff_fail) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--tolerance",
        "0.1",
        "--json",
    ]);
    assert_eq!(code, 3, "{diff_fail}");
    assert_eq!(diff_fail["ok"], false);
    assert!(diff_fail["diff_pct"].as_f64().unwrap() > 0.1);

    // --update with wrong --expect-hash must fail and leave golden untouched (updated: false)
    let golden_path = dir.join("goldens/scene_t0_all.png");
    let before = std::fs::read(&golden_path).unwrap();
    let (code, guard_fail) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--expect-hash",
        "0000000000000000",
        "--update",
        "--json",
    ]);
    assert_eq!(code, 3, "{guard_fail}");
    assert_eq!(guard_fail["ok"], false);
    assert_eq!(guard_fail["updated"], false);
    assert_eq!(std::fs::read(&golden_path).unwrap(), before);

    // --update with wrong --expect-hash when golden does NOT exist yet must exit 3
    // with updated: false and must NOT create the golden PNG.
    let missing_golden = dir.join("goldens/never_created.png");
    let (code, missing_guard_fail) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--golden",
        missing_golden.to_str().unwrap(),
        "--expect-hash",
        "0000000000000000",
        "--update",
        "--json",
    ]);
    assert_eq!(code, 3, "{missing_guard_fail}");
    assert_eq!(missing_guard_fail["ok"], false);
    assert_eq!(missing_guard_fail["updated"], false);
    assert!(
        !missing_golden.exists(),
        "failed assertion must not create a missing golden PNG"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn verify_layer_toggles_and_log_checks() {
    let dir = fixture_dir("layers");
    // Very narrow button with long label triggers a real UI overflow warning.
    let scene = write_scene(
        &dir,
        "[0.2, 0.6, 0.95, 1.0]",
        "VeryLongOverflowingButtonLabelText",
        60,
    );
    let sp = scene.to_str().unwrap();

    let (c_ui_off, v_gp) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--hide-ui",
        "--update",
        "--json",
    ]);
    assert_eq!(c_ui_off, 0, "{v_gp}");
    assert_eq!(v_gp["layer_mode"], "gameplay_only");

    let (c_gp_off, v_ui) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--hide-gameplay",
        "--update",
        "--json",
    ]);
    assert_eq!(c_gp_off, 0, "{v_ui}");
    assert_eq!(v_ui["layer_mode"], "ui_only");

    assert_ne!(
        v_gp["image_hash"], v_ui["image_hash"],
        "hide-ui and hide-gameplay must produce distinct renders"
    );

    // --expect-log matching real UI warning ("no font resolved") -> exit 0
    let (code, log_ok) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--hide-gameplay",
        "--expect-log",
        "no font resolved",
        "--json",
    ]);
    assert_eq!(code, 0, "{log_ok}");
    assert_eq!(log_ok["log_checks"]["ok"], true);
    assert_eq!(log_ok["log_checks"]["expected_matched"], 1);

    // --expect-log missing -> exit 3
    let (code, log_miss) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--hide-gameplay",
        "--expect-log",
        "definitely_not_in_logs",
        "--json",
    ]);
    assert_eq!(code, 3, "{log_miss}");
    assert_eq!(log_miss["log_checks"]["ok"], false);

    // --forbid-log hit -> exit 3
    let (code, forbid_hit) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--hide-gameplay",
        "--forbid-log",
        "no font resolved",
        "--json",
    ]);
    assert_eq!(code, 3, "{forbid_hit}");
    assert_eq!(forbid_hit["log_checks"]["ok"], false);

    // --forbid-log clean -> exit 0
    let (code, forbid_ok) = run_json(&[
        "verify",
        sp,
        "--width",
        "108",
        "--height",
        "192",
        "--hide-gameplay",
        "--forbid-log",
        "panic_marker",
        "--json",
    ]);
    assert_eq!(code, 0, "{forbid_ok}");
    assert_eq!(forbid_ok["log_checks"]["ok"], true);

    // Mutually exclusive flags rejected with exit 1
    let (code, conflict) = run_json(&["verify", sp, "--hide-ui", "--hide-gameplay", "--json"]);
    assert_eq!(code, 1, "{conflict}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn verify_preserves_legacy_spec_mode() {
    let dir = fixture_dir("spec");
    write_scene(&dir, "[0.4, 0.7, 0.9, 1.0]", "Play", 280);
    let spec = dir.join("verify.json");
    std::fs::write(
        &spec,
        r#"{ "scene": "scene.json", "validate": true, "sim": { "ticks": 2, "seed": 42 } }"#,
    )
    .unwrap();
    let (code, value) = run_json(&["verify", "--spec", spec.to_str().unwrap(), "--json"]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["ok"], true);
    assert_eq!(value["steps"], 2);
    let _ = std::fs::remove_dir_all(&dir);
}
