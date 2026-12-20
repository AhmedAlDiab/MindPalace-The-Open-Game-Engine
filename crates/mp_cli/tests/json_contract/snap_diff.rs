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
        "--json",
    ]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true);
    assert_eq!(json["changed_pixels"], 0);
    assert_eq!(json["changed_pct"], 0.0);
    assert!(json["dirty_bbox"].is_null());
    assert_eq!(json["affected_entities"], serde_json::json!([]));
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
    assert_eq!(j_no["affected_entities"], serde_json::json!([]));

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

    for (a, b) in [
        (&missing, &valid_10),
        (&bad, &valid_10),
        (&valid_10, &valid_12),
    ] {
        let out = run(&[
            "snap",
            "--diff",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
            "--json",
        ]);
        let json = stdout_json(&out);
        assert_eq!(out.status.code(), Some(1), "{json}");
        assert_eq!(json["ok"], false, "{json}");
        assert_eq!(json["exit_code"], 1, "{json}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
