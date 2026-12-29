//! Integration tests for unified hybrid 2D+3D Scene v1 components (`Mesh3D`, `Camera3D`).

use mp_runtime::prelude::*;
use mp_schema::{Scene, validate_scene};

fn minimal_hybrid_json() -> &'static str {
    r#"{
      "version": 1,
      "name": "hybrid_demo",
      "canvas": { "width": 1080, "height": 2400 },
      "ui": {
        "root": {
          "type": "stack",
          "direction": "column",
          "children": [
            { "name": "score_label", "type": "text", "text": "0" }
          ]
        }
      },
      "root_entities": [
        {
          "id": 10,
          "name": "mesh_b",
          "components": {
            "Mesh3D": {
              "primitive": "sphere",
              "position": [1.0, 2.0, 3.0],
              "color": [0.2, 0.5, 0.9, 1.0]
            }
          }
        },
        {
          "id": 2,
          "name": "mesh_a",
          "components": {
            "Mesh3D": {
              "mesh": "assets/hero.mpm2",
              "texture": "assets/hero.png",
              "scale": [2.0, 2.0, 2.0]
            }
          }
        },
        {
          "id": 5,
          "name": "hidden_mesh",
          "components": {
            "Mesh3D": { "primitive": "Box" },
            "Visible": false
          }
        },
        {
          "id": 3,
          "name": "cam3d",
          "components": {
            "Camera3D": {
              "eye": [0.0, 4.0, 10.0],
              "target": [0.0, 0.0, 0.0],
              "fov_deg": 55.0,
              "near": 0.1,
              "far": 200.0
            }
          }
        },
        {
          "id": 4,
          "name": "hud_badge",
          "components": {
            "Transform": { "x": 100.0, "y": 100.0 },
            "ShapeSdf": { "shape": "circle", "size": [40.0, 40.0] }
          }
        }
      ]
    }"#
}

#[test]
fn hybrid_scene_validates_hydrates_and_filters_visible_meshes() {
    let scene = validate_scene("hybrid.scene.json", minimal_hybrid_json())
        .expect("hybrid scene must validate cleanly");
    let app = GameApp::from_scene(scene, 42).expect("build app");

    let cam = app.active_camera_3d().expect("Camera3D present");
    assert_eq!(cam.eye, [0.0, 4.0, 10.0]);
    assert_eq!(cam.fov_deg, 55.0);

    let mut visited = Vec::new();
    app.for_each_mesh_3d(|id, mesh| {
        visited.push((id.raw(), mesh.primitive, mesh.mesh.clone()));
    });
    assert_eq!(
        visited,
        vec![
            (2, None, Some("assets/hero.mpm2".to_owned())),
            (10, Some(Primitive3D::Sphere), None),
        ],
        "expected deterministic StableId order skipping Visible(false) entity 5"
    );
}

#[test]
fn mesh_3d_validation_rejects_unsafe_paths_missing_source_and_bad_values() {
    let wrap = |mesh_json: &str| {
        format!(
            r#"{{
              "version": 1, "name": "bad",
              "canvas": {{ "width": 100, "height": 100 }},
              "root_entities": [{{ "id": 1, "components": {{ "Mesh3D": {mesh_json} }} }}]
            }}"#
        )
    };

    let err_missing = validate_scene("s.json", &wrap("{}")).unwrap_err();
    assert!(err_missing.errors.iter().any(|e| e.code == "MISSING_FIELD"));

    let err_mesh_path = validate_scene("s.json", &wrap(r#"{"mesh": "../evil.mpm2"}"#)).unwrap_err();
    assert!(err_mesh_path.errors.iter().any(|e| e.code == "UNSAFE_PATH"));

    let err_tex_path = validate_scene(
        "s.json",
        &wrap(r#"{"primitive": "plane", "texture": "/etc/passwd"}"#),
    )
    .unwrap_err();
    assert!(err_tex_path.errors.iter().any(|e| e.code == "UNSAFE_PATH"));

    let err_neg_scale = validate_scene(
        "s.json",
        &wrap(r#"{"primitive": "box", "scale": [1.0, -1.0, 1.0]}"#),
    )
    .unwrap_err();
    assert!(
        err_neg_scale
            .errors
            .iter()
            .any(|e| e.code == "INVALID_VALUE")
    );

    let err_color = validate_scene(
        "s.json",
        &wrap(r#"{"primitive": "box", "color": [1.5, 0.0, 0.0, 1.0]}"#),
    )
    .unwrap_err();
    assert!(err_color.errors.iter().any(|e| e.code == "INVALID_COLOR"));

    let (_, warnings) = mp_schema::validate_scene_with_warnings(
        "s.json",
        &wrap(r#"{"primitive": "box", "scale": [0.0, 1.0, 1.0]}"#),
    )
    .expect("zero scale warns instead of erroring");
    assert!(warnings.iter().any(|w| w.code == "ZERO_SCALE"));

    let mut nan_scene: Scene =
        serde_json::from_str(&wrap(r#"{"primitive": "box"}"#)).expect("parse");
    nan_scene.root_entities[0]
        .components
        .mesh_3d
        .as_mut()
        .unwrap()
        .position[0] = f32::NAN;
    let mut report = mp_schema::ValidationReport::default();
    mp_schema::validate::validate_scene_semantics("s.json", &nan_scene, &mut report);
    assert!(report.errors.iter().any(|e| e.code == "NON_FINITE"));
}

#[test]
fn camera_3d_validation_rejects_degenerate_and_duplicate_cameras() {
    let wrap = |cam_json: &str| {
        format!(
            r#"{{
              "version": 1, "name": "bad",
              "canvas": {{ "width": 100, "height": 100 }},
              "root_entities": [{{ "id": 1, "components": {{ "Camera3D": {cam_json} }} }}]
            }}"#
        )
    };

    let err_same = validate_scene(
        "s.json",
        &wrap(r#"{"eye": [1.0, 2.0, 3.0], "target": [1.0, 2.0, 3.0]}"#),
    )
    .unwrap_err();
    assert!(err_same.errors.iter().any(|e| e.code == "INVALID_VALUE"));

    let err_clip = validate_scene("s.json", &wrap(r#"{"near": 5.0, "far": 5.0}"#)).unwrap_err();
    assert!(err_clip.errors.iter().any(|e| e.code == "INVALID_VALUE"));

    let err_near = validate_scene("s.json", &wrap(r#"{"near": 0.0, "far": 50.0}"#)).unwrap_err();
    assert!(err_near.errors.iter().any(|e| e.code == "INVALID_VALUE"));

    let err_fov = validate_scene("s.json", &wrap(r#"{"fov_deg": 180.0}"#)).unwrap_err();
    assert!(err_fov.errors.iter().any(|e| e.code == "INVALID_VALUE"));

    let err_ortho = validate_scene("s.json", &wrap(r#"{"ortho_half_height": 0.0}"#)).unwrap_err();
    assert!(err_ortho.errors.iter().any(|e| e.code == "INVALID_VALUE"));

    let dup_json = r#"{
      "version": 1, "name": "dup",
      "canvas": { "width": 100, "height": 100 },
      "root_entities": [
        { "id": 1, "components": { "Camera3D": {} } },
        { "id": 2, "components": { "Camera3D": {} } }
      ]
    }"#;
    let err_dup = validate_scene("s.json", dup_json).unwrap_err();
    assert!(err_dup.errors.iter().any(|e| e.code == "DUPLICATE_CAMERA"));
}
