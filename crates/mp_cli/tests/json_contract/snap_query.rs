use super::{fixture_dir, run, stdout_json, write};

fn query_scene() -> &'static str {
    r#"{
  "version": 1,
  "name": "query_test",
  "canvas": { "width": 400, "height": 600, "background": [0.05, 0.05, 0.08, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [20, 20, 20, 20],
      "gap": 20,
      "children": [
        { "name": "top_btn", "type": "button", "label": "Top", "width": 160, "height": 60 },
        { "name": "bot_btn", "type": "button", "label": "Bot", "width": 160, "height": 60 },
        {
          "name": "closed_modal",
          "type": "modal",
          "open": false,
          "children": [
            { "name": "modal_btn", "type": "button", "label": "Inside", "width": 120, "height": 48 }
          ]
        }
      ]
    }
  },
  "root_entities": [
    {
      "id": 1,
      "name": "hero",
      "components": {
        "Transform": { "x": 200.0, "y": 400.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [60.0, 60.0], "corner_radius": 8.0, "fill": [1.0, 0.3, 0.2, 1.0] }
      }
    }
  ]
}"#
}

#[test]
fn snap_query_passes_ui_and_entity_assertions_and_reports_closed_modal_hidden() {
    let dir = fixture_dir("snap-query-pass");
    let scene = dir.join("scene.json");
    write(&scene, query_scene());
    let out = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--query",
        "top_btn above bot_btn",
        "--query",
        "top_btn min_gap:20 bot_btn",
        "--query",
        "hero inside_canvas",
        "--query",
        "modal_btn hidden",
        "--json",
    ]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true);
    assert_eq!(json["query_count"], 4);
    assert_eq!(json["failed_count"], 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_query_fails_when_visible_false_or_assertion_fails() {
    let dir = fixture_dir("snap-query-fail");
    let scene = dir.join("scene.json");
    write(&scene, query_scene());
    let out = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--query",
        "modal_btn visible",
        "--query",
        "bot_btn above top_btn",
        "--json",
    ]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(1), "{json}");
    assert_eq!(json["ok"], false);
    assert_eq!(json["failed_count"], 2);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snap_query_rejects_malformed_and_unknown_targets_with_json_envelope() {
    let dir = fixture_dir("snap-query-err");
    let scene = dir.join("scene.json");
    write(&scene, query_scene());
    for bad in [
        "just_one_token",
        "nonexistent visible",
        "hero nearby",
        "hero beside top_btn",
        "hero min_gap:-1 top_btn",
        "hero min_gap:NaN top_btn",
        "hero min_gap:inf top_btn",
        "hero min_gap: top_btn",
    ] {
        let out = run(&[
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--query",
            bad,
            "--json",
        ]);
        let json = stdout_json(&out);
        assert_eq!(out.status.code(), Some(1), "{bad}: {json}");
        assert_eq!(json["ok"], false, "{bad}: {json}");
        assert_eq!(json["exit_code"], 1, "{bad}: {json}");
        let error = json["error"].as_str().expect("error message");
        if bad == "nonexistent visible" {
            assert!(
                error.contains("unknown query target `nonexistent`"),
                "{json}"
            );
        } else {
            for grammar in [
                "visible|hidden|inside_canvas",
                "above|below|left_of|right_of|inside|overlaps|disjoint|aligned_x|aligned_y|min_gap:N",
                "finite and >= 0",
            ] {
                assert!(error.contains(grammar), "{bad}: {json}");
            }
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
