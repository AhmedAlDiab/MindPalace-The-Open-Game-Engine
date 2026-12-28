//! Integration contract tests for `mp snap --shots <spec.json>`.

use super::{fixture_dir, run, stdout_json};

#[test]
fn shot_tick_limit_matches_runtime_limit() {
    assert_eq!(mp_tools::shots::MAX_SHOT_TICKS, mp_runtime::MAX_SIM_TICKS);
}

#[test]
fn snap_shots_renders_presets_with_hide_ui_and_safe_area() {
    let dir = fixture_dir("snap-shots-ok");
    let scene = dir.join("scene.json");
    std::fs::write(
        &scene,
        r#"{
            "version": 1,
            "name": "shot_demo",
            "canvas": { "width": 120, "height": 80, "background": [0.1, 0.1, 0.2, 1.0] },
            "ui": {
                "root": {
                    "type": "stack",
                    "direction": "column",
                    "children": [
                        { "type": "button", "name": "hud_btn", "label": "Go", "width": 60, "height": 24 }
                    ]
                }
            },
            "root_entities": [
                {
                    "id": 1,
                    "name": "box1",
                    "components": {
                        "Transform": { "x": 60.0, "y": 40.0, "scale_x": 1.0, "scale_y": 1.0 },
                        "ShapeSdf": {
                            "shape": "rounded_rect",
                            "size": [40.0, 40.0],
                            "corner_radius": 6.0,
                            "fill": [1.0, 0.2, 0.2, 1.0]
                        }
                    }
                }
            ]
        }"#,
    )
    .unwrap();
    let spec = dir.join("shots.json");
    std::fs::write(
        &spec,
        r#"{
            "out_dir": "out",
            "scene": "scene.json",
            "seed": 7,
            "date": "2026-01-01",
            "safe_area": [4, 8, 4, 8],
            "shots": [
                { "name": "phone", "preset": "play-phone-1080x1920", "tick": 2 },
                { "name": "feature", "preset": "play-feature-1024x500", "tick": 2, "hide_ui": true },
                { "name": "phone_again", "preset": "play-phone-1080x1920", "tick": 2 },
                { "name": "ui_safe", "width": 120, "height": 80, "tick": 2 },
                { "name": "ui_nosafe", "width": 120, "height": 80, "tick": 2, "safe_area": [0, 0, 0, 0] },
                { "name": "ui_hidden", "width": 120, "height": 80, "tick": 2, "hide_ui": true }
            ]
        }"#,
    )
    .unwrap();

    let output = run(&["snap", "--shots", spec.to_str().unwrap(), "--json"]);
    assert!(
        output.status.success(),
        "stderr: {}\nstdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true);
    assert_eq!(value["count"], 6);
    let shots = value["shots"].as_array().unwrap();
    assert_eq!(shots[0]["name"], "phone");
    assert_eq!(shots[0]["width"], 1080);
    assert_eq!(shots[0]["height"], 1920);
    assert_eq!(shots[1]["name"], "feature");
    assert_eq!(shots[1]["width"], 1024);
    assert_eq!(shots[1]["height"], 500);
    assert_eq!(shots[1]["hide_ui"], true);
    // Identical scene/seed/date/tick produce the exact same state hash.
    assert_eq!(shots[0]["state_hash"], shots[2]["state_hash"]);
    for name in [
        "phone.png",
        "feature.png",
        "phone_again.png",
        "ui_safe.png",
        "ui_nosafe.png",
        "ui_hidden.png",
    ] {
        let p = dir.join("out").join(name);
        let bytes = std::fs::read(&p).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{name} must be PNG");
    }

    // hide_ui removes UI pixels from the capture.
    let img_safe = mp_tools::png_ops::read_png(dir.join("out/ui_safe.png")).unwrap();
    let img_nosafe = mp_tools::png_ops::read_png(dir.join("out/ui_nosafe.png")).unwrap();
    let img_hidden = mp_tools::png_ops::read_png(dir.join("out/ui_hidden.png")).unwrap();
    let non_bg_safe = shots[3]["non_background_pixels"].as_u64().unwrap();
    let non_bg_hidden = shots[5]["non_background_pixels"].as_u64().unwrap();
    assert!(
        non_bg_hidden < non_bg_safe,
        "hide_ui must remove UI pixels: hidden={non_bg_hidden}, safe={non_bg_safe}"
    );
    assert_ne!(img_safe.rgba, img_hidden.rgba, "hide_ui must change pixels");
    assert_ne!(
        img_safe.rgba, img_nosafe.rgba,
        "safe_area [4,8,4,8] must shift UI layout pixels"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snap_shots_rejects_path_traversal_and_duplicates() {
    let dir = fixture_dir("snap-shots-bad");
    std::fs::write(
        dir.join("s.json"),
        r#"{"version":1,"name":"s","canvas":{"width":64,"height":64},"root_entities":[]}"#,
    )
    .unwrap();
    let trav = dir.join("trav.json");
    std::fs::write(
        &trav,
        r#"{"out_dir":"../escape","scene":"s.json","preset":"play-feature-1024x500","shots":[{"name":"a"}]}"#,
    )
    .unwrap();
    let out = run(&["snap", "--shots", trav.to_str().unwrap(), "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let j = stdout_json(&out);
    assert_eq!(j["ok"], false);
    let err = j["error"].as_str().unwrap_or("");
    assert!(
        err.contains("..") || err.contains("escape") || err.contains("relative"),
        "expected traversal error, got: {j}"
    );

    let dup = dir.join("dup.json");
    std::fs::write(
        &dup,
        r#"{"out_dir":"out","scene":"s.json","preset":"play-feature-1024x500","shots":[{"name":"a"},{"name":"a"}]}"#,
    )
    .unwrap();
    let out2 = run(&["snap", "--shots", dup.to_str().unwrap(), "--json"]);
    assert_eq!(out2.status.code(), Some(1));
    let j2 = stdout_json(&out2);
    assert_eq!(j2["ok"], false);
    let err2 = j2["error"].as_str().unwrap_or("");
    assert!(
        err2.contains("duplicate"),
        "expected duplicate error, got: {j2}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snap_shots_reports_ui_summary_only_when_ui_is_visible() {
    let dir = fixture_dir("snap-shots-ui");
    let scene = dir.join("scene.json");
    std::fs::write(
        &scene,
        r#"{
            "version": 1,
            "name": "shot_ui",
            "canvas": { "width": 200, "height": 160, "background": [0.1, 0.1, 0.2, 1.0] },
            "root_entities": [],
            "ui": {
                "root": {
                    "type": "stack",
                    "direction": "column",
                    "children": [
                        { "type": "button", "name": "go_btn", "label": "Go", "width": 120, "height": 48 }
                    ]
                }
            }
        }"#,
    )
    .unwrap();
    let spec = dir.join("shots.json");
    std::fs::write(
        &spec,
        r#"{
            "out_dir": "out",
            "scene": "scene.json",
            "shots": [
                { "name": "with_ui", "width": 200, "height": 160 },
                { "name": "no_ui", "width": 200, "height": 160, "hide_ui": true }
            ]
        }"#,
    )
    .unwrap();
    let output = run(&[
        "snap",
        "--shots",
        spec.to_str().unwrap(),
        "--verbose",
        "--json",
    ]);
    let value = stdout_json(&output);
    let shots = value["shots"].as_array().unwrap();
    assert_eq!(shots[0]["ui"]["widgets"][0]["name"], "go_btn");
    assert!(shots[1].get("ui").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
