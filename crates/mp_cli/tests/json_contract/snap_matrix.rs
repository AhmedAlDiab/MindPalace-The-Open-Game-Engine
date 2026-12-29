use super::{fixture_dir, run, stdout_json, write};

fn ui_scene(canvas_w: u32, canvas_h: u32, ui_json: &str) -> String {
    format!(
        r#"{{
  "version": 1,
  "name": "matrix_test",
  "canvas": {{ "width": {canvas_w}, "height": {canvas_h}, "background": [0.05, 0.05, 0.08, 1.0] }},
  "ui": {ui_json},
  "root_entities": []
}}"#
    )
}

#[test]
fn snap_matrix_clean_scene_passes_four_profiles() {
    let dir = fixture_dir("snap-matrix-clean");
    let scene = dir.join("scene.json");
    write(
        &scene,
        &ui_scene(
            1080,
            2400,
            r#"{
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
  }"#,
        ),
    );
    let out = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--matrix",
        "--json",
    ]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true);
    assert_eq!(json["profile_count"], 4);
    assert_eq!(json["violation_count"], 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_matrix_detects_143px_touch_target_and_allows_144px() {
    let dir = fixture_dir("snap-matrix-touch");
    let small = dir.join("small.json");
    let exact = dir.join("exact.json");
    write(
        &small,
        &ui_scene(
            1080,
            2400,
            r#"{
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "children": [
        { "name": "tiny_btn", "type": "button", "label": "Go", "width": 143, "height": 144 }
      ]
    }
  }"#,
        ),
    );
    write(
        &exact,
        &ui_scene(
            1080,
            2400,
            r#"{
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "children": [
        { "name": "exact_btn", "type": "button", "label": "Go", "width": 144, "height": 144 }
      ]
    }
  }"#,
        ),
    );
    let out_small = run(&[
        "snap",
        "--scene",
        small.to_str().unwrap(),
        "--matrix",
        "--json",
    ]);
    let j_small = stdout_json(&out_small);
    assert_eq!(out_small.status.code(), Some(1), "{j_small}");
    let profiles = j_small["profiles"].as_array().unwrap();
    let has_touch = profiles.iter().any(|p| {
        p["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["kind"] == "touch_target_too_small" && v["target"] == "tiny_btn")
    });
    assert!(has_touch, "expected touch_target_too_small: {j_small}");

    let out_exact = run(&[
        "snap",
        "--scene",
        exact.to_str().unwrap(),
        "--matrix",
        "--json",
    ]);
    let j_exact = stdout_json(&out_exact);
    // 144px passes all three 1080x2400 profiles, and fails phone_9_16 (scaled to 38.4dp < 48dp).
    assert_eq!(out_exact.status.code(), Some(1), "{j_exact}");
    assert_eq!(j_exact["ok"], false, "{j_exact}");
    assert_eq!(j_exact["violation_count"], 1, "{j_exact}");
    for (profile_name, expected_count) in [
        ("phone_9_16", 1),
        ("phone_9_20", 0),
        ("phone_9_20_scale_112", 0),
        ("phone_9_20_banner_150", 0),
    ] {
        let p = j_exact["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["profile"] == profile_name)
            .unwrap();
        assert_eq!(
            p["violation_count"], expected_count,
            "profile {profile_name}: {p}"
        );
    }
    let p_exact = j_exact["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["profile"] == "phone_9_20")
        .unwrap();
    let any_touch_exact = p_exact["violations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["kind"] == "touch_target_too_small");
    assert!(
        !any_touch_exact,
        "144px should pass 48dp on 1080x2400: {p_exact}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_matrix_detects_banner_collision_and_low_contrast() {
    let dir = fixture_dir("snap-matrix-banner-wcag");
    let scene = dir.join("scene.json");
    write(
        &scene,
        &ui_scene(
            1080,
            2400,
            r#"{
    "theme": {
      "bg": [1.0, 1.0, 1.0, 1.0],
      "surface": [0.95, 0.95, 0.95, 0.5],
      "text": [0.92, 0.92, 0.92, 1.0]
    },
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [0, 2260, 0, 0],
      "children": [
        { "name": "low_btn", "type": "button", "label": "Low", "width": 300, "height": 150 }
      ]
    }
  }"#,
        ),
    );
    let out = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--matrix",
        "--json",
    ]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(1), "{json}");
    let profiles = json["profiles"].as_array().unwrap();
    let banner = profiles
        .iter()
        .find(|p| p["profile"] == "phone_9_20_banner_150")
        .unwrap();
    let b_viols = banner["violations"].as_array().unwrap();
    assert!(
        b_viols.iter().any(|v| v["kind"] == "low_contrast_wcag"),
        "expected low_contrast_wcag: {banner}"
    );
    assert!(
        b_viols.iter().any(|v| v["kind"] == "banner_collision"),
        "expected banner_collision on phone_9_20_banner_150: {banner}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_matrix_landscape_manifest_uses_landscape_profiles_and_skip_matrix_works() {
    let dir = fixture_dir("snap-matrix-landscape");
    write(
        &dir.join("mindpalace.toml"),
        "[game]\nid = \"com.example.land\"\norientation = \"landscape\"\n",
    );
    let scene = dir.join("scenes/main.scene.json");
    std::fs::create_dir_all(scene.parent().unwrap()).unwrap();
    write(
        &scene,
        &ui_scene(
            1280,
            720,
            r#"{
    "root": {
      "type": "stack",
      "direction": "row",
      "padding": [24, 24, 24, 24],
      "gap": 24,
      "children": [
        { "name": "play_btn", "type": "button", "label": "Play", "width": 160, "height": 110 },
        { "name": "opts_btn", "type": "button", "label": "Opts", "width": 160, "height": 110 }
      ]
    }
  }"#,
        ),
    );
    let out = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--matrix",
        "--json",
    ]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true);
    assert_eq!(json["profile_count"], 4);
    assert_eq!(json["violation_count"], 0);
    assert_eq!(json["profiles"][0]["profile"], "phone_16_9");
    assert_eq!(json["profiles"][0]["width"], 1920);
    assert_eq!(json["profiles"][0]["height"], 1080);

    let check_out = run(&[
        "check",
        dir.to_str().unwrap(),
        "--ticks",
        "1",
        "--skip-matrix",
        "--json",
    ]);
    let check_json = stdout_json(&check_out);
    assert_eq!(check_out.status.code(), Some(0), "{check_json}");
    let matrix_stage = check_json["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "matrix")
        .expect("matrix stage present");
    assert_eq!(matrix_stage["skipped"], true);
    assert_eq!(matrix_stage["reason"], "--skip-matrix requested");
    std::fs::remove_dir_all(dir).unwrap();
}
