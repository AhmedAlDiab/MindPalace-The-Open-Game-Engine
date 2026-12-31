use super::{fixture_dir, run_in, stdout_json, write};

fn perception_scene() -> &'static str {
    r#"{
  "version": 1,
  "name": "perception_test",
  "canvas": { "width": 200, "height": 200, "background": [0.08, 0.08, 0.12, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [10, 10, 10, 10],
      "gap": 10,
      "children": [
        { "name": "play_btn", "type": "button", "label": "Play", "width": 80, "height": 40 },
        {
          "name": "hidden_modal",
          "type": "modal",
          "open": false,
          "children": [
            { "name": "secret_btn", "type": "button", "label": "No", "width": 60, "height": 30 }
          ]
        }
      ]
    }
  },
  "root_entities": [
    {
      "id": 1,
      "name": "box1",
      "components": {
        "Transform": { "x": 120.0, "y": 120.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [40.0, 40.0], "corner_radius": 6.0, "fill": [1.0, 0.3, 0.2, 1.0] }
      }
    }
  ]
}"#
}

#[test]
fn snap_ascii_and_dom_run_cpu_only_without_writing_png() {
    let dir = fixture_dir("snap-perception-cpu");
    let scene = std::path::absolute(dir.join("scene.json")).unwrap();
    write(&scene, perception_scene());
    let scene = scene.to_str().unwrap();
    let ascii_out = run_in(&dir, &["snap", "--scene", scene, "--ascii", "--json"]);
    let ascii_json = stdout_json(&ascii_out);
    assert_eq!(ascii_out.status.code(), Some(0), "{ascii_json}");
    assert_eq!(ascii_json["ok"], true);
    assert_eq!(ascii_json["ascii"]["width"], 40);
    assert_eq!(ascii_json["ascii"]["height"], 24);
    assert_eq!(ascii_json["ascii"]["rows"].as_array().unwrap().len(), 24);
    let legend = ascii_json["ascii"]["legend"].as_array().unwrap();
    assert!(legend.iter().any(|e| e["name"] == "play_btn"));
    assert!(legend.iter().all(|e| e["name"] != "secret_btn"));
    assert!(!dir.join("snap.png").exists());
    let dom_out = run_in(&dir, &["snap", "--scene", scene, "--dom", "--json"]);
    let dom_json = stdout_json(&dom_out);
    assert_eq!(dom_out.status.code(), Some(0), "{dom_json}");
    assert_eq!(dom_json["ok"], true);
    let dom = dom_json["dom"].as_array().unwrap();
    assert!(
        dom.iter()
            .any(|n| n["name"] == "play_btn" && n["text"] == "Play")
    );
    assert!(
        dom.iter()
            .any(|n| n["name"] == "secret_btn" && n["visible"] == false)
    );
    assert!(!dir.join("snap.png").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_crop_writes_exact_dimensions_for_rect_and_widget() {
    let dir = fixture_dir("snap-perception-crop");
    let scene = std::path::absolute(dir.join("scene.json")).unwrap();
    write(&scene, perception_scene());
    let scene = scene.to_str().unwrap();

    for (crop, width, height) in [("10,20,50,30", 50, 30), ("play_btn", 80, 40)] {
        let out = run_in(&dir, &["snap", "--scene", scene, "--crop", crop, "--json"]);
        let json = stdout_json(&out);
        assert_eq!(out.status.code(), Some(0), "{crop}: {json}");
        assert_eq!(json["ok"], true);
        assert_eq!(json["width"], width);
        assert_eq!(json["height"], height);
        let png = mp_tools::png_ops::read_png(dir.join("snap.png")).unwrap();
        assert_eq!((png.width, png.height), (width, height), "{crop}");
    }
    std::fs::remove_file(dir.join("snap.png")).unwrap();
    for (crop, filename, width, height) in [
        ("10,20,50,30", "rect.png", 50, 30),
        ("play_btn", "widget.png", 80, 40),
    ] {
        let out = run_in(
            &dir,
            &[
                "snap", "--scene", scene, "--crop", crop, "--out", filename, "--json",
            ],
        );
        let json = stdout_json(&out);
        assert_eq!(out.status.code(), Some(0), "{crop}: {json}");
        assert_eq!(json["ok"], true);
        assert_eq!(json["out"], filename);
        assert_eq!(json["width"], width);
        assert_eq!(json["height"], height);
        let png = mp_tools::png_ops::read_png(dir.join(filename)).unwrap();
        assert_eq!((png.width, png.height), (width, height), "{crop}");
        assert!(!dir.join("snap.png").exists());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_crop_rejects_empty_unknown_and_out_of_bounds() {
    let dir = fixture_dir("snap-perception-crop-err");
    let scene = std::path::absolute(dir.join("scene.json")).unwrap();
    write(&scene, perception_scene());
    let scene = scene.to_str().unwrap();
    for (bad, expected) in [
        ("10,10,0,20", "must have positive width/height"),
        ("missing_widget", "unknown crop target `missing_widget`"),
        ("500,500,20,20", "is outside 200x200"),
    ] {
        let out = run_in(&dir, &["snap", "--scene", scene, "--crop", bad, "--json"]);
        let json = stdout_json(&out);
        assert_eq!(out.status.code(), Some(1), "{bad}: {json}");
        assert_eq!(json["ok"], false, "{bad}: {json}");
        assert_eq!(json["exit_code"], 1, "{bad}: {json}");
        assert!(
            json["error"].as_str().is_some_and(|s| s.contains(expected)),
            "{bad}: {json}"
        );
        assert!(!dir.join("snap.png").exists(), "{bad} wrote a PNG");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
