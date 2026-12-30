//! Contract tests for compact `--json` CLI output (Invariant #6).
//!
//! Every `--json` invocation must print exactly one JSON object on stdout —
//! no preamble, no progress noise — so agents can parse tool output in a
//! single cheap call. Error paths report `{"ok": false, ...}` on stdout
//! with the documented exit codes (1 validation, 3 `--expect` divergence).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

#[path = "json_contract/hardening.rs"]
mod hardening;
#[path = "json_contract/launch_defaults.rs"]
mod launch_defaults;
#[path = "json_contract/pass11.rs"]
mod pass11;
#[path = "json_contract/scene_entity_fields.rs"]
mod scene_entity_fields;
#[path = "json_contract/scene_spans.rs"]
mod scene_spans;
#[path = "json_contract/snap_diff.rs"]
mod snap_diff;
#[path = "json_contract/snap_matrix.rs"]
mod snap_matrix;
#[path = "json_contract/snap_perception.rs"]
mod snap_perception;
#[path = "json_contract/snap_query.rs"]
mod snap_query;
#[path = "json_contract/snap_shots.rs"]
mod snap_shots;
#[path = "json_contract/transitions.rs"]
mod transitions;

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (msg.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

#[test]
fn schema_digest_raw_bytes_are_locked() {
    let output = run(&["schema", "digest"]);
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), 2_047);
    assert!(output.stdout.len() <= 2_048);
    assert_eq!(
        sha256_hex(&output.stdout),
        "2d468808be3907b6dbe1922900f10dea5a5e6778366f1d5f484c22188ee3dbf0"
    );
    assert_eq!(output.stdout, include_bytes!("fixtures/schema-digest.txt"));
}

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("mp-json-contract-{}-{tag}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

fn run(args: &[&str]) -> Output {
    Command::new(mp())
        .args(args)
        .output()
        .expect("mp binary runs")
}

fn run_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(mp())
        .current_dir(dir)
        .args(args)
        .output()
        .expect("mp binary runs")
}

/// Parse stdout as one JSON object; fails on any preamble/noise lines.
fn stdout_json(output: &Output) -> serde_json::Value {
    let text = String::from_utf8(output.stdout.clone()).expect("stdout is utf8");
    serde_json::from_str(text.trim())
        .unwrap_or_else(|error| panic!("stdout must be a single JSON object ({error}): {text:?}"))
}

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).expect("write fixture");
}

#[test]
fn bake_font_json_reports_outputs_and_missing_glyphs() {
    let font = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/m2_arcade/assets/fonts/Silkscreen-Regular.ttf");
    let dir = fixture_dir("font-json");
    let out = dir.join("nested/font");
    for verbose in [false, true] {
        let mut args = vec![
            "bake",
            "font",
            font.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--charset",
            " A\u{10ffff}",
            "--size",
            "16",
            "--json",
        ];
        if verbose {
            args.push("--verbose");
        }
        let output = run(&args);
        let value = stdout_json(&output);
        assert_eq!(output.status.code(), Some(0), "{value}");
        assert!(output.stderr.is_empty(), "{:?}", output.stderr);
        assert_eq!(value["ok"], true);
        assert_eq!(value["requested_chars"], 3);
        assert_eq!(value["glyphs"], 1);
        assert_eq!(value["no_ink"], serde_json::json!([" "]));
        assert_eq!(value["missing"], serde_json::json!(["\u{10ffff}"]));
        assert!(value["width"].as_u64().unwrap() > 0);
        assert!(value["height"].as_u64().unwrap() > 0);
        for key in ["font_path", "rgba_path"] {
            assert!(Path::new(value[key].as_str().unwrap()).is_file());
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bake_font_json_failure_is_a_single_error_envelope() {
    let dir = fixture_dir("font-json-error");
    let input = dir.join("missing.ttf");
    let out = dir.join("font");
    for invalid_font in [false, true] {
        if invalid_font {
            write(&input, "not a font");
        }
        let output = run(&[
            "bake",
            "font",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--json",
        ]);
        let value = stdout_json(&output);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(value["ok"], false);
        assert_eq!(value["exit_code"], 2);
        assert!(
            value["error"]
                .as_str()
                .is_some_and(|error| !error.is_empty())
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

const MINIMAL_SCENE: &str = r#"{
  "version": 1,
  "name": "json-contract",
  "canvas": { "width": 270, "height": 600 },
  "root_entities": [{
    "id": 1,
    "name": "card",
    "components": {
      "Transform": { "x": 135.0, "y": 300.0 },
      "ShapeSdf": {
        "shape": "rounded_rect",
        "size": [180.0, 120.0],
        "corner_radius": 16.0,
        "fill": [0.2, 0.6, 0.9, 1.0]
      }
    }
  }]
}"#;

#[test]
fn successful_validation_warning_output_does_not_spuriously_truncate() {
    let dir = fixture_dir("validate-warning");
    let mut scene: serde_json::Value = serde_json::from_str(MINIMAL_SCENE).unwrap();
    scene["transitions"] = serde_json::json!([{}, {}]);
    write(&dir.join("main.scene.json"), &scene.to_string());
    let output = run_in(&dir, &["validate", "--json", "main.scene.json"]);
    std::fs::remove_dir_all(dir).unwrap();
    let value = stdout_json(&output);
    assert_eq!(output.status.code(), Some(0), "{value}");
    assert_eq!(value["ok"], true);
    assert_eq!(value["warnings"][0]["code"], "IGNORED_TRANSITIONS");
    assert!(value.get("truncated").is_none());
}

#[test]
fn validate_json_is_single_compact_object() {
    let dir = fixture_dir("validate-ok");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let output = run(&["validate", "--json", scene.to_str().unwrap()]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
    assert!(value["file"].is_string());
}

#[test]
fn validate_json_failure_is_single_object_with_exit_1() {
    let dir = fixture_dir("validate-bad");
    let scene = dir.join("bad.scene.json");
    write(
        &scene,
        r#"{"version":1,"name":"bad","canvas":{"width":10,"height":10},"bogus":true}"#,
    );
    let output = run(&["validate", "--json", scene.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert!(value["errors"].is_array());
}

#[test]
fn check_json_is_compact_and_skip_snap_reports_null_ui_problems() {
    let dir = fixture_dir("check-ok");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let output = run(&[
        "check",
        "--json",
        "--skip-snap",
        "--ticks",
        "2",
        scene.to_str().unwrap(),
    ]);
    let value = stdout_json(&output);
    assert_eq!(output.status.code(), Some(0), "{value}");
    assert_eq!(value["ok"], true);
    assert_eq!(value["ui_problems"], serde_json::Value::Null);
    assert_eq!(value["stages"].as_array().unwrap().len(), 5);
    assert_eq!(
        value["stages"][0],
        serde_json::json!({
            "name": "cargo",
            "skipped": true,
            "reason": "no Cargo project"
        })
    );
    assert_eq!(value["stages"][1]["name"], "validate");
    assert_eq!(value["stages"][2]["name"], "sim");
    assert_eq!(value["stages"][3]["name"], "snap");
    assert_eq!(value["stages"][3]["skipped"], true);
    assert_eq!(value["stages"][4]["name"], "budget");
    assert!(output.stdout.len() < 1_024, "{} bytes", output.stdout.len());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn check_expect_state_uses_json_equality_and_preserves_divergence_exit() {
    let dir = fixture_dir("check-state");
    let scene = dir.join("main.scene.json");
    let state = dir.join("state.json");
    write(&scene, MINIMAL_SCENE);
    let simulation = run(&[
        "sim",
        "--json",
        "--ticks",
        "2",
        "--dump-state",
        state.to_str().unwrap(),
        scene.to_str().unwrap(),
    ]);
    assert_eq!(simulation.status.code(), Some(0));
    let parsed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&state).unwrap()).unwrap();
    write(&state, &serde_json::to_string_pretty(&parsed).unwrap());

    let same_state = run(&[
        "check",
        "--json",
        "--skip-snap",
        "--ticks",
        "2",
        "--expect-state",
        state.to_str().unwrap(),
        scene.to_str().unwrap(),
    ]);
    assert_eq!(
        same_state.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&same_state.stdout)
    );

    let different = run(&[
        "check",
        "--json",
        "--skip-snap",
        "--ticks",
        "2",
        "--expect",
        "0000000000000000",
        scene.to_str().unwrap(),
    ]);
    assert_eq!(different.status.code(), Some(3));
    assert_eq!(stdout_json(&different)["ok"], false);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn map_json_is_compact_sorted_and_normalized() {
    let dir = fixture_dir("map-ok");
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    write(
        &dir.join("mindpalace.toml"),
        "[project]\nname = \"Map Game\"\nmain_scene = \"scenes/main.scene.json\"\n\n[game]\nid = \"com.example.map\"\nversion = \"0.1.0\"\norientation = \"portrait\"\n",
    );
    write(
        &dir.join("scenes/main.scene.json"),
        r#"{
          "version": 1,
          "name": "Map Game",
          "canvas": { "width": 1080, "height": 2400 },
          "root_entities": [
            { "id": 9, "name": "zeta", "components": { "Transform": { "x": 1, "y": 2 }, "SpriteRenderer": { "atlas": "../assets/tex.atlas.json", "frame": "hero" } } },
            { "id": 2, "name": "alpha", "components": { "Transform": { "x": 3, "y": 4 }, "TextMsdf": { "font": "../assets/font.msdf.json", "text": "Hi" } } },
            { "id": 5, "components": { "Camera2D": { "x": 540, "y": 1200 } } },
            { "id": 7, "name": "fourth", "components": { "Transform": {} } },
            { "id": 8, "name": "fifth", "components": { "Transform": {} } }
          ],
          "ui": { "root": { "type": "stack", "children": [
            { "type": "button", "label": "Play" },
            { "type": "text", "text": "Score" },
            { "type": "image", "sprite": "hero", "atlas": "../assets/tex.atlas.json" }
          ] } }
        }"#,
    );
    let output = run(&["map", "--json", dir.to_str().unwrap()]);
    let value = stdout_json(&output);
    assert_eq!(output.status.code(), Some(0), "{value}");
    assert!(output.stdout.len() < 2_048, "{} bytes", output.stdout.len());
    assert_eq!(value["scene"], "scenes/main.scene.json");
    assert_eq!(value["project"], "Map Game");
    assert_eq!(value["counts"]["entities"], 5);
    assert_eq!(value["omitted"]["entities"], 1);
    assert_eq!(value["entities"][0]["id"], 2);
    assert_eq!(value["entities"][0]["name"], "alpha");
    assert_eq!(value["ui"]["kinds"]["button"], 1);
    assert_eq!(value["ui"]["kinds"]["text"], 1);
    assert_eq!(value["ui"]["kinds"]["image"], 1);
    assert_eq!(value["assets"]["atlases"][0], "assets/tex.atlas.json");
    assert_eq!(value["assets"]["fonts"][0], "assets/font.msdf.json");
    assert!(
        value["assets"]["frames"]
            .as_array()
            .unwrap()
            .iter()
            .any(|frame| frame == "assets/tex.atlas.json#hero")
    );
    assert_eq!(value["rust"]["packages"], serde_json::json!([]));

    let verbose = run(&["map", "--json", "--verbose", dir.to_str().unwrap()]);
    let verbose_value = stdout_json(&verbose);
    assert_eq!(verbose.status.code(), Some(0));
    assert_eq!(verbose_value["entities"].as_array().unwrap().len(), 5);
    assert_eq!(verbose_value["omitted"]["entities"], 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn doctor_api_diff_reports_current_drift_and_flag_conflict() {
    let dir = fixture_dir("api-diff");
    let created = run(&["new", dir.to_str().unwrap(), "--json"]);
    assert_eq!(
        created.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&created.stderr)
    );

    let current = run_in(&dir, &["doctor", "--api-diff", "--json"]);
    let current_value = stdout_json(&current);
    assert_eq!(current.status.code(), Some(0), "{current_value}");
    assert_eq!(current_value["ok"], true);
    assert_eq!(current_value["mode"], "api-diff");
    assert_eq!(current_value["project"]["status"], "current");
    assert_eq!(current_value["project"]["present"], 7);
    assert_eq!(current_value["skill_pack_version"], 34);
    assert_eq!(current_value["project"]["digest"], "820b2cdfc69396db");

    for selected in [&dir, &dir.join("scenes")] {
        let output = run(&["doctor", selected.to_str().unwrap(), "--api-diff", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{}", stdout_json(&output));
    }
    let nested = run_in(&dir.join("scenes"), &["doctor", "--api-diff", "--json"]);
    assert_eq!(nested.status.code(), Some(0), "{}", stdout_json(&nested));

    let skill = dir.join(".agents/skills/mindpalace/SKILL.md");
    let skill_text = std::fs::read_to_string(&skill).unwrap();
    let root = dir.join("AGENTS.md");
    let root_text = std::fs::read_to_string(&root).unwrap();
    write(
        &skill,
        &skill_text.replace("mp_skill_pack: 34", "mp_skill_pack: 12"),
    );
    std::fs::remove_file(&root).unwrap();
    let legacy = run_in(&dir, &["doctor", "--api-diff", "--json"]);
    let legacy_value = stdout_json(&legacy);
    assert_eq!(legacy.status.code(), Some(4), "{legacy_value}");
    assert_eq!(legacy_value["project"]["status"], "different");
    assert_eq!(legacy_value["project"]["version"], 12);
    assert_eq!(legacy_value["version_drift"], true);
    write(&skill, &skill_text);
    write(&root, &(root_text.clone() + "\nroot drift\n"));
    let root_drift = run_in(&dir, &["doctor", "--api-diff", "--json"]);
    assert_eq!(
        root_drift.status.code(),
        Some(4),
        "{}",
        stdout_json(&root_drift)
    );
    write(&root, &root_text);

    let reference = dir.join(".agents/skills/mindpalace/references/rust-api.md");
    let mut text = std::fs::read_to_string(&reference).unwrap();
    text.push_str("\ndrift\n");
    write(&reference, &text);
    let drifted = run_in(&dir, &["doctor", "--api-diff", "--json"]);
    let drift_value = stdout_json(&drifted);
    assert_eq!(drifted.status.code(), Some(4));
    assert_eq!(drift_value["ok"], false);
    assert_eq!(drift_value["drift"], true);
    assert_eq!(drift_value["project"]["status"], "different");

    let conflict = run(&[
        "doctor",
        "--api-diff",
        "--record-engine-path",
        dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(conflict.status.code(), Some(1));
    assert_eq!(stdout_json(&conflict)["ok"], false);
    std::fs::remove_dir_all(dir.join(".agents")).unwrap();
    let missing = run(&["doctor", dir.to_str().unwrap(), "--api-diff", "--json"]);
    let report = stdout_json(&missing);
    assert_eq!(missing.status.code(), Some(2), "{report}");
    assert_eq!(report["ok"], false);
    assert_eq!(report["project"]["status"], "missing");
    assert_eq!(report["drift"], false);
    assert!(report["message"].as_str().unwrap().contains("mp new"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn doctor_api_diff_rejects_modified_root_on_v12_legacy_digest() {
    const FILES: [&str; 6] = [
        "SKILL.md",
        "references/rust-api.md",
        "references/scene-and-ui.md",
        "references/audio-and-fx.md",
        "references/play-services.md",
        "references/android-release.md",
    ];
    let dir = fixture_dir("api-diff-v12-root");
    let created = run(&["new", dir.to_str().unwrap(), "--json"]);
    assert_eq!(
        created.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&created.stdout),
        String::from_utf8_lossy(&created.stderr)
    );
    assert_eq!(stdout_json(&created)["ok"], true);

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pack-v12");
    let pack = dir.join(".agents/skills/mindpalace");
    for relative in FILES {
        let destination = pack.join(relative);
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::copy(fixture.join(relative), destination).unwrap();
    }

    std::fs::remove_file(dir.join("AGENTS.md")).unwrap();
    let legacy = run_in(&dir, &["doctor", "--api-diff", "--json"]);
    let legacy_value = stdout_json(&legacy);
    assert_eq!(legacy.status.code(), Some(0), "{legacy_value}");
    assert_eq!(legacy_value["project"]["status"], "current");
    assert_eq!(legacy_value["project"]["version"], 12);

    write(
        &dir.join("AGENTS.md"),
        "# Modified v12 project root\n\nUser-owned content changed.\n",
    );
    let modified = run_in(&dir, &["doctor", "--api-diff", "--json"]);
    let modified_value = stdout_json(&modified);
    assert_eq!(modified.status.code(), Some(4), "{modified_value}");
    assert_eq!(modified_value["project"]["status"], "different");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn scene_set_and_patch_validate_and_preserve_bytes_on_failure() {
    let dir = fixture_dir("scene-edit");
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    write(
        &dir.join("mindpalace.toml"),
        "[project]\nname = \"Edit Game\"\nmain_scene = \"scenes/main.scene.json\"\n\n[game]\nid = \"com.example.edit\"\nversion = \"0.1.0\"\norientation = \"portrait\"\n",
    );
    let scene = dir.join("scenes/main.scene.json");
    write(
        &scene,
        "{\n  \"version\": 1,\n  \"name\": \"edit-test\",\n  \"canvas\": { \"width\": 1080, \"height\": 2400 },\n  \"root_entities\": [\n    { \"id\": 7, \"name\": \"player\", \"components\": { \"Transform\": { \"x\": 10, \"y\": 20 } } }\n  ]\n}\n",
    );
    let scene_arg = scene.to_str().unwrap();
    let original = std::fs::read(&scene).unwrap();

    let dry = run(&[
        "scene",
        "set",
        scene_arg,
        "player.Transform.x",
        "42",
        "--dry-run",
        "--json",
    ]);
    let dry_value = stdout_json(&dry);
    assert_eq!(dry.status.code(), Some(0), "{dry_value}");
    assert_eq!(dry_value["status"], "dry-run");
    assert_eq!(dry_value["would_change"], true);
    assert_eq!(
        std::fs::read(&scene).unwrap(),
        original,
        "dry-run must not write"
    );

    let set = run(&[
        "scene",
        "set",
        scene_arg,
        "player.Transform.x",
        "42",
        "--json",
    ]);
    assert_eq!(set.status.code(), Some(0), "{}", stdout_json(&set));
    let updated = std::fs::read(&scene).unwrap();
    assert_ne!(updated, original);
    let noop = run(&["scene", "set", scene_arg, "#7.Transform.x", "42", "--json"]);
    assert_eq!(stdout_json(&noop)["status"], "unchanged");
    assert_eq!(
        std::fs::read(&scene).unwrap(),
        updated,
        "no-op must preserve bytes"
    );

    let background = run(&[
        "scene",
        "set",
        scene_arg,
        "@scene background",
        "[0,0,0,1]",
        "--json",
    ]);
    let bg_value = stdout_json(&background);
    assert_eq!(background.status.code(), Some(0), "{bg_value}");
    assert_eq!(bg_value["pointer"], "/canvas/background");
    let before_failures = std::fs::read(&scene).unwrap();

    for args in [
        vec![
            "scene",
            "set",
            scene_arg,
            "missing.Transform.x",
            "1",
            "--json",
        ],
        vec![
            "scene",
            "set",
            scene_arg,
            "canvas.width",
            "\"wide\"",
            "--json",
        ],
        vec![
            "scene",
            "set",
            scene_arg,
            "player.components.SpriteRenderer",
            "{\"atlas\":\"../assets/missing.atlas.json\",\"frame\":\"x\"}",
            "--json",
        ],
    ] {
        let failed = run(&args);
        assert_eq!(
            failed.status.code(),
            Some(1),
            "{args:?}: {}",
            String::from_utf8_lossy(&failed.stdout)
        );
        assert_eq!(stdout_json(&failed)["ok"], false);
        assert_eq!(
            std::fs::read(&scene).unwrap(),
            before_failures,
            "failures must preserve bytes: {args:?}"
        );
    }

    let patch = run(&[
        "scene",
        "patch",
        scene_arg,
        "[{\"op\":\"test\",\"path\":\"/root_entities/0/components/Transform/x\",\"value\":42},{\"op\":\"replace\",\"path\":\"/name\",\"value\":\"patched\"}]",
        "--json",
    ]);
    assert_eq!(patch.status.code(), Some(0), "{}", stdout_json(&patch));
    let patched = std::fs::read(&scene).unwrap();
    let failed_patch = run(&[
        "scene",
        "patch",
        scene_arg,
        "[{\"op\":\"replace\",\"path\":\"/name\",\"value\":\"nope\"},{\"op\":\"test\",\"path\":\"/name\",\"value\":\"wrong\"}]",
        "--json",
    ]);
    assert_eq!(failed_patch.status.code(), Some(1));
    assert_eq!(
        std::fs::read(&scene).unwrap(),
        patched,
        "failed patch must roll back"
    );

    let dry_patch = run(&[
        "scene",
        "patch",
        scene_arg,
        "[{\"op\":\"replace\",\"path\":\"/name\",\"value\":\"dry\"}]",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(stdout_json(&dry_patch)["status"], "dry-run");
    assert_eq!(std::fs::read(&scene).unwrap(), patched);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn manifest_typos_report_the_unknown_key_and_exit_one() {
    let dir = fixture_dir("manifest-typo");
    for table in [
        "",
        "[project]",
        "[game]",
        "[features]",
        "[android]",
        "[window]",
        "[sim]",
    ] {
        write(
            &dir.join("mindpalace.toml"),
            &format!("{table}\ntypo = true\n"),
        );
        let output = run(&["validate", dir.to_str().unwrap(), "--json"]);
        let report = stdout_json(&output);
        assert_eq!(output.status.code(), Some(1), "{table}: {report}");
        assert!(
            report["error"]
                .as_str()
                .unwrap()
                .contains("unknown field `typo`"),
            "{report}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn preview_reports_a_missing_explicit_shader_without_creating_it() {
    let dir = fixture_dir("preview-shader");
    let scene = dir.join("main.scene.json");
    let shader = dir.join("missing.wgsl");
    write(&scene, MINIMAL_SCENE);
    let output = run(&[
        "preview",
        scene.to_str().unwrap(),
        "--shader",
        shader.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing.wgsl"));
    assert!(!shader.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn record_rejects_missing_output_parent_before_opening_preview() {
    let dir = fixture_dir("record-output");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let output = run(&[
        "record",
        "--out",
        dir.join("missing").join("input.json").to_str().unwrap(),
        scene.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("parent"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bisect_finds_first_divergent_tick_and_trace_emits_entity_range() {
    let dir = fixture_dir("bisect-trace");
    let scene = dir.join("main.scene.json");
    let good = dir.join("good.json");
    let changed = dir.join("changed.json");
    write(&scene, MINIMAL_SCENE);
    write(&good, r#"{"events":[]}"#);
    write(
        &changed,
        r#"{"events":[{"tick":2,"target":1,"x":5.0,"y":6.0}]}"#,
    );
    let bisect = run(&[
        "bisect",
        "--ticks",
        "5",
        "--input",
        changed.to_str().unwrap(),
        "--baseline-input",
        good.to_str().unwrap(),
        "--json",
        scene.to_str().unwrap(),
    ]);
    assert_eq!(bisect.status.code(), Some(3));
    let value = stdout_json(&bisect);
    assert_eq!(value["first_tick"], 2);
    assert_eq!(value["first_diff"]["entity_id"], 1);
    assert_eq!(value["first_diff"]["component"], "Transform");
    assert_eq!(value["first_diff"]["field"], "x");
    assert_eq!(value["total_diffs_at_tick"], 2);
    assert!(bisect.stdout.len() < 1024);

    let trace = run(&[
        "trace",
        "--entity",
        "card",
        "--ticks",
        "1..3",
        "--input",
        changed.to_str().unwrap(),
        "--json",
        scene.to_str().unwrap(),
    ]);
    assert_eq!(trace.status.code(), Some(0));
    let value = stdout_json(&trace);
    assert_eq!(value["entity_id"], 1);
    assert_eq!(value["ticks"].as_array().unwrap().len(), 3);
    assert_eq!(value["ticks"][1]["components"]["Transform"]["x"], 5.0);
    assert!(trace.stdout.len() < 2_000);

    let expected = dir.join("expected-state.json");
    let sim = run(&[
        "sim",
        "--ticks",
        "3",
        "--dump-state",
        expected.to_str().unwrap(),
        "--json",
        scene.to_str().unwrap(),
    ]);
    assert_eq!(sim.status.code(), Some(0), "{}", stdout_json(&sim));
    let checked = run(&[
        "bisect",
        "--ticks",
        "3",
        "--expect-state",
        expected.to_str().unwrap(),
        "--json",
        scene.to_str().unwrap(),
    ]);
    assert_eq!(checked.status.code(), Some(0), "{}", stdout_json(&checked));
    assert_eq!(stdout_json(&checked)["first_tick"], serde_json::Value::Null);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sim_json_is_single_object_and_expect_divergence_exits_3() {
    let dir = fixture_dir("sim");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let ok = run(&[
        "sim",
        scene.to_str().unwrap(),
        "--ticks",
        "10",
        "--seed",
        "42",
        "--json",
    ]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let value = stdout_json(&ok);
    assert_eq!(value["ok"], true);
    assert!(value["state_hash"].as_str().is_some_and(|h| !h.is_empty()));

    let divergent = run(&[
        "sim",
        scene.to_str().unwrap(),
        "--ticks",
        "10",
        "--seed",
        "42",
        "--expect",
        "0000000000000000",
        "--json",
    ]);
    assert_eq!(divergent.status.code(), Some(3));
    let value = stdout_json(&divergent);
    assert_eq!(
        value["ok"], false,
        "divergence must not report success: {value}"
    );
    assert_eq!(value["expected"], "0000000000000000");
    assert_eq!(value["actual"], value["state_hash"]);
    assert_ne!(value["state_hash"], "0000000000000000");
}

#[test]
fn sim_json_is_byte_identical_across_runs() {
    let dir = fixture_dir("sim-deterministic");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let args = [
        "sim",
        scene.to_str().unwrap(),
        "--ticks",
        "10",
        "--seed",
        "42",
        "--json",
    ];
    let first = run(&args);
    let second = run(&args);
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(second.status.code(), Some(0));
    assert_eq!(
        first.stdout, second.stdout,
        "`mp sim --json` must not include wall-clock noise"
    );
    assert!(
        stdout_json(&first).get("elapsed_ms").is_none(),
        "elapsed_ms is opt-in via --timings"
    );
}

#[test]
fn invalid_cli_flags_exit_1_but_help_exits_0() {
    let invalid = run(&["sim", "--definitely-not-a-flag"]);
    assert_eq!(
        invalid.status.code(),
        Some(1),
        "clap usage errors use the validation exit code, stderr: {}",
        String::from_utf8_lossy(&invalid.stderr)
    );
    assert!(invalid.stdout.is_empty(), "no JSON on a usage error");

    let help = run(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(!help.stdout.is_empty());
}

#[test]
fn validate_json_carries_hints_and_caps_errors() {
    let dir = fixture_dir("validate-hints");
    let scene = dir.join("bad.scene.json");
    // Unknown field + invalid enum: both must carry self-explaining hints.
    write(
        &scene,
        r#"{"version":1,"name":"bad","canvas":{"width":10,"height":10},
            "root_entities":[{"components":{"ShapeSdf":{"shape":"triangle","size":[10,10],"bogus":1}}}]}"#,
    );
    let output = run(&["validate", "--json", scene.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    let errors = value["errors"].as_array().expect("errors array");
    assert!(!errors.is_empty());
    let with_hint = errors
        .iter()
        .filter(|e| e["hint"].as_str().is_some_and(|h| !h.is_empty()))
        .count();
    assert!(with_hint >= 1, "expected a hint on the enum error: {value}");
    assert_eq!(
        errors[0]["hint"],
        "expected one of: rect, rounded_rect, circle, ellipse, hexagon"
    );
    assert_eq!(value["truncated"], false);
}

#[test]
fn validate_json_caps_error_count_at_fifty() {
    let dir = fixture_dir("validate-cap");
    let scene = dir.join("many.scene.json");
    let entities: Vec<String> = (0..60)
        .map(|i| format!(r#"{{"id":{i},"name":"","components":{{}}}}"#))
        .collect();
    let text = format!(
        r#"{{"version":1,"name":"many","canvas":{{"width":10,"height":10}},"root_entities":[{}]}}"#,
        entities.join(",")
    );
    write(&scene, &text);
    let output = run(&["validate", "--json", scene.to_str().unwrap()]);
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(output.status.code(), Some(1));
    let errors = value["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 50);
    assert!(errors.iter().all(|error| error["code"] == "EMPTY_NAME"));
    assert_eq!(value["truncated"], true);
}

#[test]
fn build_android_missing_shell_failure_is_quiet_json() {
    // A project dir without android/settings.gradle.kts must fail with the
    // structured failure shape (log_path may be null before any Gradle run,
    // but the key exists and stdout stays a single JSON object).
    let dir = fixture_dir("build-noshell");
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    write(
        &dir.join("mindpalace.toml"),
        "[project]\nname = \"noshell\"\n\n[game]\nid = \"com.mindpalace.noshell\"\n\n[android]\nversion_code = 1\n",
    );
    write(
        &dir.join("scenes/main.scene.json"),
        r#"{"version":1,"name":"noshell","canvas":{"width":100,"height":100},"root_entities":[]}"#,
    );
    let output = run(&[
        "build",
        "android",
        "--release",
        "--apk",
        "--json",
        dir.to_str().unwrap(),
    ]);
    assert_eq!(
        output.status.code(),
        Some(4),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["error_class"], "toolchain");
    assert!(
        value["hint"].as_str().unwrap().contains("restore"),
        "{value}"
    );
    assert_eq!(value.get("log_path"), Some(&serde_json::Value::Null));
    assert!(value["error_excerpt"].is_array());
}

#[test]
fn validate_json_verbose_parses_cleanly() {
    let dir = fixture_dir("validate-verbose");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let output = run(&["validate", "--json", "--verbose", scene.to_str().unwrap()]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
}

#[test]
fn new_json_verbose_parses_cleanly() {
    let dir = fixture_dir("new-verbose");
    let project = dir.join("game");
    let output = run(&["new", project.to_str().unwrap(), "--json", "--verbose"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bench_json_verbose_parses_cleanly() {
    let output = run(&[
        "bench",
        "--quads",
        "16",
        "--frames",
        "2",
        "--json",
        "--verbose",
    ]);
    assert_bench_report(&output);
}

#[test]
fn diff_json_reports_ok_false_on_exit_3() {
    let dir = fixture_dir("diff-divergent");
    let left = dir.join("left.json");
    let right = dir.join("right.json");
    write(&left, r#"{"tick":1,"state":{"hp":3}}"#);
    write(&right, r#"{"tick":2,"state":{"hp":2}}"#);
    let output = run(&[
        "diff",
        left.to_str().unwrap(),
        right.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false, "exit 3 must never say ok: {value}");
    assert!(value["total"].as_u64().unwrap() > 0);
    assert_eq!(value["diffs"][0]["path"], "/state/hp");
}

#[test]
fn bench_json_reports_the_build_profile() {
    // A standalone renderer benchmark must not resolve even an invalid engine override.
    let dir = fixture_dir("standalone-bench");
    let output = run_in(
        &dir,
        &[
            "--engine-path",
            ".",
            "bench",
            "--quads",
            "16",
            "--frames",
            "2",
            "--json",
        ],
    );
    assert_bench_report(&output);
    std::fs::remove_dir_all(dir).unwrap();
}

fn assert_bench_report(output: &Output) {
    let value = stdout_json(output);
    assert!(value.get("physics_step").is_none());
    assert_eq!(value["quads"], 16);
    assert_eq!(value["frames"], 2);
    if cfg!(debug_assertions) {
        assert_eq!(value["profile"], "debug");
        assert_eq!(value["timing_gate_applies"], false);
        assert!(
            value["note"]
                .as_str()
                .is_some_and(|n| !n.is_empty() && n.contains("debug"))
        );
        assert_eq!(value["ok"], true);
        assert_eq!(output.status.code(), Some(0));
    } else {
        let measured_ok = value["measured_ok"].as_bool().unwrap();
        assert_eq!(value["profile"], "release");
        assert_eq!(value["timing_gate_applies"], true);
        assert!(value.get("note").is_none());
        assert_eq!(value["ok"], measured_ok);
        assert_eq!(output.status.code(), Some(if measured_ok { 0 } else { 4 }));
    }
}

#[test]
fn physics_bench_validates_frames_before_engine_lookup() {
    let dir = fixture_dir("physics-bench");
    for (frames, code, hint) in [("0", 1, "--frames"), ("1", 4, "--engine-path")] {
        let args = [
            "bench",
            "--physics",
            "--frames",
            frames,
            "--engine-path",
            ".",
        ];
        let text = run_in(&dir, &args);
        assert_eq!(text.status.code(), Some(code));
        assert!(text.stdout.is_empty());
        assert!(String::from_utf8_lossy(&text.stderr).contains(hint));

        let mut args = args.to_vec();
        args.push("--json");
        let output = run_in(&dir, &args);
        let value = stdout_json(&output);
        assert_eq!(output.status.code(), Some(code), "{value}");
        assert_eq!(value["ok"], false);
        assert_eq!(value["exit_code"], code);
        assert!(value["error"].as_str().unwrap().contains(hint));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn physics_bench_missing_cargo_is_one_toolchain_error() {
    let dir = fixture_dir("no-cargo");
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(mp())
        .current_dir(&dir)
        .env("PATH", std::env::join_paths([&dir]).expect("join PATH"))
        .env_remove("CARGO")
        .arg("--engine-path")
        .arg(engine)
        .args(["bench", "--physics", "--json"])
        .output()
        .unwrap();
    let value = stdout_json(&output);
    assert_eq!(output.status.code(), Some(4), "{value}");
    assert_eq!(value["ok"], false);
    assert_eq!(value["exit_code"], 4);
    assert!(value["error"].as_str().unwrap().contains("cargo"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_json_is_single_object() {
    let dir = fixture_dir("snap");
    let scene = dir.join("main.scene.json");
    write(&scene, MINIMAL_SCENE);
    let out = dir.join("snap.png");
    let output = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
    assert_eq!(value["width"], 270);
    assert!(out.is_file(), "snap wrote the PNG");
    // No UI in this scene: the diagnostics key must be omitted entirely.
    assert!(
        value.get("ui").is_none(),
        "ui diagnostics omitted without a ui doc: {value}"
    );
}

#[test]
fn validate_surfaces_zero_scale_and_empty_text_warnings_with_ok_true() {
    let dir = fixture_dir("schema-warnings");
    let font_meta = r#"{"version":1,"image":"font.msdf.rgba","width":2,"height":2,"size":32,"px_range":4,"line_height":40,"glyphs":{"A":{"x":0,"y":0,"w":2,"h":2,"advance":10,"offset_x":0,"offset_y":0}}}"#;
    write(&dir.join("font.msdf.json"), font_meta);
    std::fs::write(dir.join("font.msdf.rgba"), vec![0u8; 16]).unwrap();
    let scene = dir.join("main.scene.json");
    write(
        &scene,
        r#"{
            "version": 1,
            "name": "warnings_ok",
            "canvas": { "width": 200, "height": 200 },
            "root_entities": [{
                "id": 1,
                "components": {
                    "Transform": { "x": 10, "y": 10, "scale_x": 0.0 },
                    "TextMsdf": { "font": "font.msdf.json", "text": "" }
                }
            }]
        }"#,
    );
    let output = run(&["validate", "--json", scene.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0));
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
    let warnings = value["warnings"].as_array().expect("warnings array");
    let zero = warnings
        .iter()
        .find(|w| w["code"] == "ZERO_SCALE")
        .expect("ZERO_SCALE warning");
    assert_eq!(
        zero["hint"],
        "entity is hidden at zero scale; prefer `Visible: false`"
    );
    let empty = warnings
        .iter()
        .find(|w| w["code"] == "EMPTY_TEXT")
        .expect("EMPTY_TEXT warning");
    assert_eq!(
        empty["hint"],
        "empty text renders nothing; populate at runtime"
    );

    let text = run(&["validate", scene.to_str().unwrap()]);
    assert_eq!(text.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&text.stderr);
    assert!(stderr.contains("ZERO_SCALE"), "{stderr}");
    assert!(stderr.contains("EMPTY_TEXT"), "{stderr}");
}
