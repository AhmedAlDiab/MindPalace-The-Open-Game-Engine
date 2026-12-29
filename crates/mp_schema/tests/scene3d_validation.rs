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

#[test]
fn validates_phase1_materials_and_local_lights() {
    let valid = r#"{
  "version": 1,
  "camera": { "eye": [0, 3, 6], "target": [0, 0, 0], "fov_deg": 45.0 },
  "light": { "intensity": 1.2, "cast_shadows": true },
  "point_lights": [{ "pos": [1, 2, 3], "intensity": 2.0, "range": 8.0 }],
  "spot_lights": [{ "pos": [0, 4, 0], "dir": [0, -1, 0], "range": 12.0, "inner_deg": 12.0, "outer_deg": 28.0 }],
  "entities": [
    {
      "id": "leaf",
      "mesh": {
        "src": "assets/leaf.mesh",
        "alpha_cutoff": 0.5,
        "double_sided": true,
        "cast_shadows": true,
        "receive_shadows": true,
        "specular_exponent": 16.0,
        "specular_strength": 0.3
      }
    }
  ]
}"#;
    let scene = validate_scene_3d("lights.scene3d.json", valid).expect("valid lights");
    assert_eq!(scene.point_lights.len(), 1);
    assert_eq!(scene.spot_lights.len(), 1);
    assert_eq!(scene.entities[0].mesh.alpha_cutoff, 0.5);

    let too_many_pts = (0..17)
        .map(|i| format!(r#"{{"pos":[{i},0,0]}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let overflow = format!(
        r#"{{"version":1,"camera":{{"eye":[0,0,5],"target":[0,0,0]}},"point_lights":[{too_many_pts}]}}"#
    );
    assert!(validate_scene_3d("overflow.scene3d.json", &overflow).is_err());

    let bad_cases = [
        r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"light":{"intensity":-1.0}}"#,
        r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"point_lights":[{"pos":[0,0,0],"range":0.0}]}"#,
        r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"spot_lights":[{"pos":[0,0,0],"dir":[0,0,0]}]}"#,
        r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"spot_lights":[{"pos":[0,0,0],"inner_deg":40.0,"outer_deg":20.0}]}"#,
        r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"entities":[{"id":"a","mesh":{"src":"a.mesh","alpha_cutoff":1.5}}]}"#,
        r#"{"version":1,"camera":{"eye":[0,0,5],"target":[0,0,0]},"entities":[{"id":"a","mesh":{"src":"a.mesh","specular_strength":-0.1}}]}"#,
    ];
    for case in bad_cases {
        assert!(
            validate_scene_3d("bad.scene3d.json", case).is_err(),
            "{case}"
        );
    }
}

#[test]
fn rejects_more_than_max_scene_3d_entities() {
    let mut entities = String::new();
    for i in 0..=mp_schema::scene3d::MAX_SCENE_3D_ENTITIES {
        if i > 0 {
            entities.push(',');
        }
        entities.push_str(r#"{"id":"e","mesh":{"src":"a.mesh"}}"#);
    }
    let json = format!(
        r#"{{"version":1,"camera":{{"eye":[0,0,5],"target":[0,0,0]}},"entities":[{entities}]}}"#
    );
    let report = validate_scene_3d("big.scene3d.json", &json).unwrap_err();
    assert!(
        report.errors.iter().any(|e| e.code == "TOO_MANY_ENTITIES"),
        "{:?}",
        report.errors
    );
}
