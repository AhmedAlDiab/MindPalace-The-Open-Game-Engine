//! Validation and deterministic expansion tests for tabular prefab instancing.

use mp_schema::{expand_prefab_instances, validate_scene};

fn codes(json: &str) -> Vec<String> {
    let report = validate_scene("prefab.scene.json", json).expect_err("expected validation error");
    report.errors.into_iter().map(|e| e.code).collect()
}

#[test]
fn valid_prefab_table_expands_deterministically() {
    let json = r#"{
        "version": 1,
        "name": "grid",
        "canvas": { "width": 320, "height": 320 },
        "prefabs": {
            "tile": {
                "components": {
                    "Transform": { "x": 0.0, "y": 0.0 },
                    "ShapeSdf": { "shape": "rounded_rect", "size": [32.0, 32.0], "fill": [0.2, 0.5, 0.9, 1.0] }
                }
            }
        },
        "instances": [
            {
                "prefab": "tile",
                "fields": ["id", "name", "x", "y", "fill"],
                "rows": [
                    [10, "t0", 16.0, 16.0, [1.0, 0.0, 0.0, 1.0]],
                    [11, "t1", 64.0, 16.0, [0.0, 1.0, 0.0, 1.0]]
                ]
            }
        ]
    }"#;
    let scene = validate_scene("grid.scene.json", json).expect("valid scene");
    let expanded = expand_prefab_instances(&scene).expect("expands");
    assert_eq!(expanded.len(), 2);
    assert_eq!(expanded[0].id, Some(10));
    assert_eq!(expanded[0].name.as_deref(), Some("t0"));
    assert_eq!(expanded[0].components.transform.as_ref().unwrap().x, 16.0);
    assert_eq!(expanded[1].id, Some(11));
    assert_eq!(
        expanded[1].components.shape_sdf.as_ref().unwrap().fill,
        [0.0, 1.0, 0.0, 1.0]
    );
}

#[test]
fn validates_unknown_prefab_arity_fields_duplicates_and_ids() {
    let unknown_prefab = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "instances": [{ "prefab": "nope", "fields": ["x"], "rows": [[1]] }]
    }"#;
    assert!(codes(unknown_prefab).contains(&"UNKNOWN_PREFAB".to_owned()));

    let bad_field = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "prefabs": { "t": { "components": { "Transform": {} } } },
        "instances": [{ "prefab": "t", "fields": ["bogus"], "rows": [[1]] }]
    }"#;
    assert!(codes(bad_field).contains(&"UNKNOWN_INSTANCE_FIELD".to_owned()));

    let dup_field = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "prefabs": { "t": { "components": { "Transform": {} } } },
        "instances": [{ "prefab": "t", "fields": ["x", "x"], "rows": [[1, 2]] }]
    }"#;
    assert!(codes(dup_field).contains(&"DUPLICATE_INSTANCE_FIELD".to_owned()));

    let arity = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "prefabs": { "t": { "components": { "Transform": {} } } },
        "instances": [{ "prefab": "t", "fields": ["x", "y"], "rows": [[1]] }]
    }"#;
    assert!(codes(arity).contains(&"INSTANCE_ARITY".to_owned()));

    let dup_row = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "prefabs": { "t": { "components": { "Transform": {} } } },
        "instances": [{ "prefab": "t", "fields": ["x"], "rows": [[1], [1]] }]
    }"#;
    assert!(codes(dup_row).contains(&"DUPLICATE_INSTANCE_ROW".to_owned()));

    let dup_id = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "root_entities": [{ "id": 5, "components": {} }],
        "prefabs": { "t": { "components": { "Transform": {} } } },
        "instances": [{ "prefab": "t", "fields": ["id", "x"], "rows": [[5, 1.0]] }]
    }"#;
    assert!(codes(dup_id).contains(&"DUPLICATE_ID".to_owned()));
}
