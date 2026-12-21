//! Schema validation tests for `Material2d`.

use mp_schema::{Material2d, Scene, ValidationReport, validate_scene};

fn scene_with_material(mat_json: &str) -> String {
    format!(
        r#"{{
            "version": 1,
            "name": "mat_demo",
            "canvas": {{ "width": 320, "height": 240 }},
            "root_entities": [{{
                "id": 1,
                "components": {{
                    "Transform": {{ "x": 160.0, "y": 120.0 }},
                    "Material2d": {mat_json}
                }}
            }}]
        }}"#
    )
}

#[test]
fn valid_material_round_trips_and_omits_when_absent() {
    let json = scene_with_material(
        r#"{ "shader": "shaders/tint.wgsl", "params": [1.0, 0.5, 0.25, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] }"#,
    );
    let scene = validate_scene("s.json", &json).expect("valid material");
    let mat = scene.root_entities[0]
        .components
        .material_2d
        .as_ref()
        .expect("material present");
    assert_eq!(mat.shader, "shaders/tint.wgsl");
    assert_eq!(mat.params[1], 0.5);

    let default_mat = scene_with_material(r#"{ "shader": "a.wgsl" }"#);
    let scene_def = validate_scene("s.json", &default_mat).expect("default params");
    assert_eq!(
        scene_def.root_entities[0]
            .components
            .material_2d
            .as_ref()
            .unwrap()
            .params,
        [0.0; 16]
    );

    let bare: Scene = serde_json::from_str(
        r#"{"version":1,"name":"b","canvas":{"width":10,"height":10},"root_entities":[{}]}"#,
    )
    .unwrap();
    assert!(!serde_json::to_string(&bare).unwrap().contains("Material2d"));
}

#[test]
fn rejects_empty_non_wgsl_unknown_and_non_finite_material() {
    let empty =
        validate_scene("s.json", &scene_with_material(r#"{ "shader": "  " }"#)).unwrap_err();
    assert!(empty.errors.iter().any(|e| e.code == "EMPTY_ASSET_PATH"));

    let bad_ext = validate_scene(
        "s.json",
        &scene_with_material(r#"{ "shader": "tint.glsl" }"#),
    )
    .unwrap_err();
    assert!(
        bad_ext
            .errors
            .iter()
            .any(|e| e.code == "INVALID_SHADER_PATH")
    );

    let unknown = validate_scene(
        "s.json",
        &scene_with_material(r#"{ "shader": "a.wgsl", "extra": 1 }"#),
    )
    .unwrap_err();
    assert!(unknown.errors.iter().any(|e| e.code == "UNKNOWN_FIELD"));

    let mut report = ValidationReport::default();
    let mut mat = Material2d {
        shader: "a.wgsl".into(),
        params: [0.0; 16],
    };
    mat.params[7] = f32::NAN;
    mp_schema::material::validate_material("s.json", "$.m", &mat, &mut report);
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "NON_FINITE" && e.path == "$.m.params[7]")
    );
}
