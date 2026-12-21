//! Validation tests for declarative `.scene3d.json` documents.

use mp_schema::scene3d::validate_scene_3d;

#[test]
fn valid_perspective_and_orthographic_scenes_pass() {
    let persp = r#"{
  "version": 1,
  "camera": { "eye": [3, 3, 7], "target": [0, 0, 0], "fov_deg": 45.0 },
  "entities": [
    {
      "id": "cube",
      "mesh": { "src": "assets/cube.mesh", "texture": "assets/cube.png", "alpha_blend": false }
    }
  ]
}"#;
    let scene = validate_scene_3d("p.scene3d.json", persp).expect("valid perspective");
    assert_eq!(scene.version, 1);
    assert_eq!(scene.entities.len(), 1);
    assert_eq!(scene.entities[0].transform.scale, [1.0, 1.0, 1.0]);

    let ortho = r#"{
  "version": 1,
  "camera": { "eye": [0, 5, 5], "target": [0, 0, 0], "ortho_half_h": 4.0, "near": 0.5, "far": 50.0 },
  "entities": []
}"#;
    assert!(validate_scene_3d("o.scene3d.json", ortho).is_ok());
}

#[test]
fn rejects_unknown_fields_bad_version_ids_camera_light_and_paths() {
    let cases = [
        (
            "unknown field",
            r#"{"version":1,"extra":true,"camera":{"eye":[0,0,5],"target":[0,0,0]}}"#,
        ),
        (
            "wrong version",
            r#"{"version":2,"camera":{"eye":[0,0,5],"target":[0,0,0]}}"#,
        ),
        (
            "empty id",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"entities":[{"id":" ","mesh":{"src":"a.mesh"}}]}"#,
        ),
        (
            "duplicate id",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"entities":[{"id":"a","mesh":{"src":"a.mesh"}},{"id":"a","mesh":{"src":"b.mesh"}}]}"#,
        ),
        (
            "near <= 0",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0],"near":0.0,"far":10.0}}"#,
        ),
        (
            "far <= near",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0],"near":5.0,"far":5.0}}"#,
        ),
        (
            "bad fov",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0],"fov_deg":180.0}}"#,
        ),
        (
            "both fov and ortho",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0],"fov_deg":45.0,"ortho_half_h":2.0}}"#,
        ),
        (
            "zero camera up",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0],"up":[0,0,0]}}"#,
        ),
        (
            "zero light dir",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"light":{"dir":[0,0,0]}}"#,
        ),
        (
            "escaping mesh traversal",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"entities":[{"id":"a","mesh":{"src":"../a.mesh"}}]}"#,
        ),
        (
            "absolute mesh path",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"entities":[{"id":"a","mesh":{"src":"/etc/a.mesh"}}]}"#,
        ),
        (
            "windows drive mesh path",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"entities":[{"id":"a","mesh":{"src":"C:\\a.mesh"}}]}"#,
        ),
        (
            "escaping texture path",
            r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"entities":[{"id":"a","mesh":{"src":"a.mesh","texture":"..\\t.png"}}]}"#,
        ),
    ];
    for (label, json) in cases {
        assert!(
            validate_scene_3d("bad.scene3d.json", json).is_err(),
            "expected failure for {label}"
        );
    }
}
