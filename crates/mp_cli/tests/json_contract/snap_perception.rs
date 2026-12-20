use super::{fixture_dir, run, stdout_json, write};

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
    let scene = dir.join("scene.json");
    write(&scene, perception_scene());
    let out = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--ascii",
        "--dom",
        "--json",
    ]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true);
    assert_eq!(json["ascii"]["width"], 40);
    assert_eq!(json["ascii"]["height"], 24);
    assert_eq!(json["ascii"]["rows"].as_array().unwrap().len(), 24);
    let legend = json["ascii"]["legend"].as_array().unwrap();
    assert!(legend.iter().any(|e| e["name"] == "play_btn"));
    assert!(legend.iter().all(|e| e["name"] != "secret_btn"));
    let dom = json["dom"].as_array().unwrap();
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
    let scene = dir.join("scene.json");
    write(&scene, perception_scene());

    let out_rect = dir.join("crop_rect.png");
    let res_rect = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--crop",
        "10,20,50,30",
        "--out",
        out_rect.to_str().unwrap(),
        "--json",
    ]);
    let j_rect = stdout_json(&res_rect);
    assert_eq!(res_rect.status.code(), Some(0), "{j_rect}");
    let img_rect = mp_tools::png_ops::read_png(&out_rect).unwrap();
    assert_eq!((img_rect.width, img_rect.height), (50, 30));

    let out_widget = dir.join("crop_widget.png");
    let res_widget = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--crop",
        "play_btn",
        "--out",
        out_widget.to_str().unwrap(),
        "--json",
    ]);
    let j_widget = stdout_json(&res_widget);
    assert_eq!(res_widget.status.code(), Some(0), "{j_widget}");
    let img_widget = mp_tools::png_ops::read_png(&out_widget).unwrap();
    assert_eq!((img_widget.width, img_widget.height), (80, 40));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_crop_rejects_empty_unknown_and_out_of_bounds() {
    let dir = fixture_dir("snap-perception-crop-err");
    let scene = dir.join("scene.json");
    write(&scene, perception_scene());
    for bad in ["10,10,0,20", "missing_widget", "500,500,20,20"] {
        let out = run(&[
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--crop",
            bad,
            "--out",
            dir.join("never.png").to_str().unwrap(),
            "--json",
        ]);
        let json = stdout_json(&out);
        assert_eq!(out.status.code(), Some(1), "{bad}: {json}");
        assert_eq!(json["ok"], false, "{bad}: {json}");
        assert_eq!(json["exit_code"], 1, "{bad}: {json}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
