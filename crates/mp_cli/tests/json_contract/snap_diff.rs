use super::{fixture_dir, run, stdout_json, write};

fn write_solid(path: &std::path::Path, w: u32, h: u32, pixel: [u8; 4], patch: Option<[u32; 4]>) {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for p in rgba.as_chunks_mut::<4>().0 {
        p.copy_from_slice(&pixel);
    }
    if let Some([px, py, pw, ph]) = patch {
        for y in py..(py + ph).min(h) {
            for x in px..(px + pw).min(w) {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    mp_tools::write_png(path, w, h, &rgba).unwrap();
}

#[test]
fn snap_diff_identical_pngs_report_zero_delta() {
    let dir = fixture_dir("snap-diff-same");
    let a = dir.join("a.png");
    let b = dir.join("b.png");
    write_solid(&a, 20, 20, [10, 20, 30, 255], None);
    write_solid(&b, 20, 20, [10, 20, 30, 255], None);
    let out = run(&[
        "snap",
        "--diff",
        a.to_str().unwrap(),
        b.to_str().unwrap(),
        "--fail-on-change",
        "--json",
    ]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true);
    assert_eq!(json["changed_pixels"], 0);
    assert_eq!(json["changed_pct"], 0.0);
    assert!(json["dirty_bbox"].is_null());
    assert_eq!(json["scene_compared"], false);
    assert_eq!(
        json.get("affected_entities"),
        Some(&serde_json::Value::Null)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_diff_rejects_repeated_pairs_before_rendering() {
    let dir = fixture_dir("snap-diff-repeat");
    write(
        &dir.join("scene.json"),
        r#"{"version":1,"name":"repeat","canvas":{"width":32,"height":32},"root_entities":[]}"#,
    );
    for gated in [false, true] {
        let mut args = vec![
            "snap",
            "--scene",
            "scene.json",
            "--diff",
            "a.png",
            "b.png",
            "--diff",
            "c.png",
            "d.png",
            "--json",
        ];
        if gated {
            args.push("--fail-on-change");
        }
        let out = super::run_in(&dir, &args);
        let value = stdout_json(&out);
        assert_eq!(out.status.code(), Some(1), "{value}");
        assert_eq!(value["ok"], false);
        assert_eq!(value["exit_code"], 1);
        assert!(value["error"].as_str().unwrap().contains("--diff"));
        assert!(!dir.join("snap.png").exists());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_diff_identical_pngs_validate_supplied_scene() {
    let dir = fixture_dir("snap-diff-same-scene");
    write_solid(&dir.join("a.png"), 32, 32, [10, 20, 30, 255], None);
    let scene = dir.join("scene.json");
    let compare = || {
        super::run_in(
            &dir,
            &[
                "snap",
                "--diff",
                "a.png",
                "a.png",
                "--scene",
                "scene.json",
                "--json",
            ],
        )
    };
    let missing = compare();
    let value = stdout_json(&missing);
    assert_eq!(missing.status.code(), Some(2), "{value}");
    assert_eq!(value["exit_code"], 2);
    assert_eq!(value["ok"], false);

    write(&scene, "not a scene");
    let invalid = compare();
    let value = stdout_json(&invalid);
    assert_eq!(invalid.status.code(), Some(1), "{value}");
    assert_eq!(value["exit_code"], 1);
    assert_eq!(value["ok"], false);

    write(
        &scene,
        r#"{"version":1,"name":"same","canvas":{"width":32,"height":32},"root_entities":[]}"#,
    );
    let valid = compare();
    let value = stdout_json(&valid);
    assert_eq!(valid.status.code(), Some(0), "{value}");
    assert_eq!(value["ok"], true);
    assert_eq!(value["changed_pixels"], 0);
    assert_eq!(value["scene_compared"], true);
    assert_eq!(value["affected_entities"], serde_json::json!([]));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_diff_reports_dirty_bbox_and_optional_affected_entities() {
    let dir = fixture_dir("snap-diff-scene");
    let a = dir.join("a.png");
    let b = dir.join("b.png");
    let scene = dir.join("scene.json");
    write_solid(&a, 100, 100, [10, 20, 30, 255], None);
    write_solid(&b, 100, 100, [10, 20, 30, 255], Some([10, 10, 20, 20]));
    write(
        &scene,
        r#"{
  "version": 1,
  "name": "diff_scene",
  "canvas": { "width": 200, "height": 200, "background": [0.05, 0.05, 0.08, 1.0] },
  "root_entities": [
    {
      "id": 1,
      "name": "hit_box",
      "components": {
        "Transform": { "x": 40.0, "y": 40.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [40.0, 40.0], "corner_radius": 2.0, "fill": [1.0, 0.0, 0.0, 1.0] }
      }
    },
    {
      "id": 2,
      "name": "far_box",
      "components": {
        "Transform": { "x": 180.0, "y": 180.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [20.0, 20.0], "corner_radius": 2.0, "fill": [0.0, 1.0, 0.0, 1.0] }
      }
    }
  ]
}"#,
    );

    let out_no_scene = run(&[
        "snap",
        "--diff",
        a.to_str().unwrap(),
        b.to_str().unwrap(),
        "--json",
    ]);
    let j_no = stdout_json(&out_no_scene);
    assert_eq!(out_no_scene.status.code(), Some(0), "{j_no}");
    assert_eq!(j_no["changed_pixels"], 400);
    assert_eq!(j_no["changed_pct"], 4.0);
    assert_eq!(j_no["dirty_bbox"], serde_json::json!([10, 10, 20, 20]));
    assert_eq!(j_no["scene_compared"], false);
    assert_eq!(
        j_no.get("affected_entities"),
        Some(&serde_json::Value::Null)
    );

    let changed = run(&[
        "snap",
        "--diff",
        a.to_str().unwrap(),
        b.to_str().unwrap(),
        "--fail-on-change",
        "--json",
    ]);
    let failure = stdout_json(&changed);
    assert_eq!(changed.status.code(), Some(3), "{failure}");
    assert_eq!(failure["ok"], false);
    assert_eq!(failure["exit_code"], 3);
    assert!(failure["error"].is_string());
    assert_eq!(failure["changed_pixels"], 400);
    assert_eq!(failure["dirty_bbox"], j_no["dirty_bbox"]);

    let out_scene = run(&[
        "snap",
        "--diff",
        a.to_str().unwrap(),
        b.to_str().unwrap(),
        "--scene",
        scene.to_str().unwrap(),
        "--json",
    ]);
    let j_sc = stdout_json(&out_scene);
    assert_eq!(out_scene.status.code(), Some(0), "{j_sc}");
    assert_eq!(j_sc["scene_compared"], true);
    assert_eq!(j_sc["manifest_defaults"], true);
    assert_eq!(j_sc["affected_entities"], serde_json::json!(["hit_box"]));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_diff_rejects_missing_invalid_and_mismatched_pngs() {
    let dir = fixture_dir("snap-diff-err");
    let valid_10 = dir.join("v10.png");
    let valid_12 = dir.join("v12.png");
    let bad = dir.join("bad.png");
    let missing = dir.join("missing.png");
    write_solid(&valid_10, 10, 10, [0, 0, 0, 255], None);
    write_solid(&valid_12, 12, 12, [0, 0, 0, 255], None);
    write(&bad, "not a png");

    for (a, b, code) in [
        (&missing, &valid_10, 2),
        (&valid_10, &missing, 2),
        (&bad, &valid_10, 1),
        (&valid_10, &valid_12, 1),
    ] {
        let out = run(&[
            "snap",
            "--diff",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
            "--json",
        ]);
        let json = stdout_json(&out);
        assert_eq!(out.status.code(), Some(code), "{json}");
        assert_eq!(json["ok"], false, "{json}");
        assert_eq!(json["exit_code"], code, "{json}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_fail_on_change_requires_diff() {
    let out = run(&["snap", "--fail-on-change", "--json"]);
    let value = stdout_json(&out);
    assert_eq!(out.status.code(), Some(1), "{value}");
    assert_eq!(value["ok"], false);
    assert!(value["error"].as_str().unwrap().contains("required"));
}

#[test]
fn snap_crop_reports_only_cropped_pixels_and_manifest_fallback() {
    let dir = fixture_dir("snap-crop-count");
    let scene = std::path::absolute(dir.join("main.scene.json")).unwrap();
    write(
        &scene,
        r#"{
        "version":1,"name":"crop","canvas":{"width":64,"height":64,"background":[0,0,0,1]},
        "root_entities":[{"id":1,"name":"box","components":{
            "Transform":{"x":32.0,"y":32.0,"scale_x":1.0,"scale_y":1.0},
            "ShapeSdf":{"shape":"rounded_rect","size":[20.0,20.0],"corner_radius":2.0,"fill":[1,0,0,1]}
        }}]
    }"#,
    );
    for (crop, count) in [("0,0,4,4", 0), ("30,30,4,4", 16)] {
        if count != 0 {
            write(&dir.join("mindpalace.toml"), "[project]\nname = \"crop\"\n");
        }
        let out = super::run_in(
            &dir,
            &[
                "snap",
                "--scene",
                scene.to_str().unwrap(),
                "--crop",
                crop,
                "--verbose",
                "--json",
            ],
        );
        let value = stdout_json(&out);
        assert_eq!(out.status.code(), Some(0), "{value}");
        assert_eq!(value["non_background_pixels"], count);
        assert_eq!(value["blank"], count == 0);
        assert_eq!(value.get("manifest_defaults").is_some(), count == 0);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
