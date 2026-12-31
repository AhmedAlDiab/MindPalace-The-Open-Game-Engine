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
    assert_eq!(json["profile_count"], 3);
    assert_eq!(json["violation_count"], 0);
    assert_eq!(json["profiles"][0]["profile"], "phone_16_9");
    assert_eq!(json["profiles"][0]["width"], 1920);
    assert_eq!(json["profiles"][0]["height"], 1080);
    let profiles = json["profiles"].as_array().unwrap();
    assert_eq!(profiles.len(), 3);
    for profile in profiles {
        let name = profile["profile"].as_str().unwrap();
        assert!(
            !name.contains("banner"),
            "landscape profiles must skip banners: {profile}"
        );
        assert_eq!(profile["banner_height_px"], 0, "{profile}");
    }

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

#[test]
fn snap_matrix_failure_json_and_verbose_emit_one_complete_envelope() {
    let dir = fixture_dir("snap-matrix-failure-envelope");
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
      "children": [
        { "name": "tiny_btn", "type": "button", "label": "Go", "width": 40, "height": 40 }
      ]
    }
  }"#,
        ),
    );
    for verbose in [false, true] {
        let mut args = vec![
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--matrix",
            "--json",
        ];
        if verbose {
            args.push("--verbose");
        }
        let out = run(&args);
        let json = stdout_json(&out);
        assert_eq!(out.status.code(), Some(1), "{json}");
        assert_eq!(json["ok"], false, "{json}");
        assert_eq!(json["exit_code"], 1, "{json}");
        assert!(
            json["error"]
                .as_str()
                .is_some_and(|error| !error.is_empty() && error.contains("violation")),
            "failure envelope must include an error: {json}"
        );
        assert_eq!(json["profile_count"], 4, "{json}");
        let violations = json["violation_count"].as_u64().unwrap();
        assert!(violations >= 1, "{json}");
        let profiles = json["profiles"].as_array().unwrap();
        assert_eq!(profiles.len(), 4, "{json}");
        let sum: u64 = profiles
            .iter()
            .map(|profile| profile["violation_count"].as_u64().unwrap())
            .sum();
        assert_eq!(sum, violations, "{json}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_matrix_profile_desktop_selector_audits_only_desktop_16_9() {
    let dir = fixture_dir("snap-matrix-desktop-selector");
    let scene = dir.join("scene.json");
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
        { "name": "play_btn", "type": "button", "label": "Play", "width": 160, "height": 110 }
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
        "--profile",
        "desktop",
        "--json",
    ]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true, "{json}");
    assert_eq!(json["profile_count"], 1, "{json}");
    assert_eq!(json["profiles"].as_array().map(Vec::len), Some(1), "{json}");
    assert_eq!(json["profiles"][0]["profile"], "desktop_16_9", "{json}");
    assert_eq!(json["profiles"][0]["banner_height_px"], 0, "{json}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_matrix_manifest_ui_desktop_custom_touch_and_input_replay() {
    let dir = fixture_dir("snap-matrix-ui-desktop-input");
    write(
        &dir.join("mindpalace.toml"),
        "[game]\nid = \"com.example.ui\"\norientation = \"portrait\"\n\n\
         [ui]\ntarget = \"desktop\"\nmin_touch_dp = 60.0\n",
    );
    let scene = dir.join("scenes/main.scene.json");
    std::fs::create_dir_all(scene.parent().unwrap()).unwrap();
    write(
        &scene,
        r#"{
  "version": 1,
  "name": "matrix_ui_desktop",
  "canvas": { "width": 1280, "height": 720, "background": [0.05, 0.05, 0.08, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "row",
      "padding": [24, 24, 24, 24],
      "children": [
        { "name": "play_btn", "type": "button", "label": "Play", "width": 160, "height": 110 }
      ]
    }
  },
  "root_entities": [
    { "id": 1, "components": { "Transform": { "x": 0.0, "y": 0.0 } } }
  ]
}"#,
    );
    let input = dir.join("replay.json");
    write(
        &input,
        r#"{"events":[{"tick":1,"target":1,"x":16.0,"y":16.0,"phase":"down"}]}"#,
    );

    let run_args = || {
        run(&[
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--matrix",
            "--tick",
            "2",
            "--input",
            input.to_str().unwrap(),
            "--json",
        ])
    };

    let out = run_args();
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(1), "{json}");
    assert_eq!(json["profile_count"], 1, "{json}");
    assert_eq!(json["profiles"][0]["profile"], "desktop_16_9", "{json}");
    assert!(
        json["profiles"][0]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["kind"] == "touch_target_too_small"
                && v["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains("< 60dp"))),
        "custom min_touch_dp must be enforced: {json}"
    );

    write(
        &dir.join("mindpalace.toml"),
        "[game]\nid = \"com.example.ui\"\norientation = \"portrait\"\n\n\
         [ui]\ntarget = \"desktop\"\nmin_touch_dp = 50.0\n",
    );
    let ok_out = run_args();
    let ok_json = stdout_json(&ok_out);
    assert_eq!(ok_out.status.code(), Some(0), "{ok_json}");
    assert_eq!(ok_json["profile_count"], 1, "{ok_json}");
    assert_eq!(
        ok_json["profiles"][0]["profile"], "desktop_16_9",
        "{ok_json}"
    );
    assert_eq!(ok_json["violation_count"], 0, "{ok_json}");
    std::fs::remove_dir_all(dir).unwrap();
}
