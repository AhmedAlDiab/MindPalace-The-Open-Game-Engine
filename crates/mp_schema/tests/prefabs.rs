//! Validation and deterministic expansion tests for tabular prefab instancing.

use mp_schema::{expand_prefab_instances, expand_prefab_instances_with_paths, validate_scene};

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

#[test]
fn prefab_definition_components_are_validated_with_prefab_paths() {
    let json = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "prefabs": {
            "bad": {
                "components": {
                    "ShapeSdf": { "shape": "rounded_rect", "size": [10.0, 10.0], "corner_radius": 20.0 }
                }
            }
        }
    }"#;
    let report = validate_scene("prefab.scene.json", json).unwrap_err();
    assert!(
        report.errors.iter().any(|e| {
            e.code == "INVALID_CORNER_RADIUS"
                && e.path == "$.prefabs.bad.components.ShapeSdf.corner_radius"
        }),
        "{:?}",
        report.errors
    );
}

#[test]
fn expanded_instance_cells_are_validated_with_row_paths() {
    let json = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "prefabs": {
            "t": {
                "components": {
                    "ShapeSdf": { "shape": "rounded_rect", "size": [16.0, 16.0] }
                }
            }
        },
        "instances": [{
            "prefab": "t",
            "fields": ["fill"],
            "rows": [[[1.5, 0.0, 0.0, 1.0]]]
        }]
    }"#;
    let report = validate_scene("prefab.scene.json", json).unwrap_err();
    assert!(
        report.errors.iter().any(|e| {
            e.code == "INVALID_COLOR"
                && e.path == "$.instances[0].rows[0].components.ShapeSdf.fill[0]"
        }),
        "{:?}",
        report.errors
    );
}

#[test]
fn instance_duplicate_ids_names_and_reserved_ids_use_row_paths() {
    let dup = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "root_entities": [{ "id": 5, "name": "shared", "components": {} }],
        "prefabs": { "t": { "components": { "Transform": {} } } },
        "instances": [{
            "prefab": "t",
            "fields": ["id", "name", "x"],
            "rows": [
                [5, "first", 1.0],
                [5, "shared", 2.0],
                [6, "shared", 3.0]
            ]
        }]
    }"#;
    let report = validate_scene("prefab.scene.json", dup).unwrap_err();
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "DUPLICATE_ID" && e.path == "$.instances[0].rows[0].id"),
        "{:?}",
        report.errors
    );
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "DUPLICATE_ID" && e.path == "$.instances[0].rows[1].id"),
        "{:?}",
        report.errors
    );
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "DUPLICATE_NAME" && e.path == "$.instances[0].rows[1].name"),
        "{:?}",
        report.errors
    );
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "DUPLICATE_NAME" && e.path == "$.instances[0].rows[2].name"),
        "{:?}",
        report.errors
    );

    let reserved = format!(
        r#"{{
            "version": 1, "name": "p", "canvas": {{ "width": 64, "height": 64 }},
            "prefabs": {{ "t": {{ "components": {{ "Transform": {{}} }} }} }},
            "instances": [{{
                "prefab": "t",
                "fields": ["id"],
                "rows": [[{}]]
            }}]
        }}"#,
        u64::MAX
    );
    let report = validate_scene("prefab.scene.json", &reserved).unwrap_err();
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "ID_RESERVED" && e.path == "$.instances[0].rows[0].id"),
        "{:?}",
        report.errors
    );
    assert!(
        report
            .errors
            .iter()
            .all(|e| e.code != "INVALID_INSTANCE_VALUE"),
        "{:?}",
        report.errors
    );
}

#[test]
fn effects_and_parents_can_target_instance_ids_and_missing_targets_use_row_paths() {
    let ok = r#"{
        "version": 1,
        "name": "deps",
        "canvas": { "width": 64, "height": 64 },
        "root_entities": [{
            "id": 1,
            "components": { "Parent": { "entity": 10 } }
        }],
        "prefabs": {
            "t": { "components": { "Transform": {} } }
        },
        "instances": [{
            "prefab": "t",
            "fields": ["id", "x"],
            "rows": [[10, 1.0]]
        }],
        "tweens": [{
            "entity": 10,
            "property": "position",
            "from": [0.0, 0.0, 0.0, 0.0],
            "to": [1.0, 1.0, 0.0, 0.0],
            "seconds": 1.0,
            "easing": "linear"
        }],
        "flipbooks": [{
            "entity": 10,
            "atlas": "fx.atlas.json",
            "frames": ["f0"],
            "fps": 12.0,
            "looping": true
        }],
        "particle_emitters": [{ "entity": 10 }]
    }"#;
    assert!(
        validate_scene("deps.scene.json", ok).is_ok(),
        "instance-provided id should satisfy effects and parents"
    );

    let missing = r#"{
        "version": 1,
        "name": "deps",
        "canvas": { "width": 64, "height": 64 },
        "prefabs": {
            "t": {
                "components": {
                    "Transform": {},
                    "Parent": { "entity": 99 }
                }
            }
        },
        "instances": [{
            "prefab": "t",
            "fields": ["id"],
            "rows": [[7]]
        }],
        "tweens": [{
            "entity": 99,
            "property": "position",
            "seconds": 1.0
        }]
    }"#;
    let report = validate_scene("deps.scene.json", missing).unwrap_err();
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "MISSING_ENTITY" && e.path == "$.tweens[0].entity"),
        "{:?}",
        report.errors
    );
    assert!(
        report.errors.iter().any(|e| {
            e.code == "PARENT_MISSING"
                && e.path == "$.instances[0].rows[0].components.Parent.entity"
        }),
        "{:?}",
        report.errors
    );
}

#[test]
fn path_aware_expansion_pairs_rows_with_paths() {
    let json = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "prefabs": { "t": { "components": { "Transform": {} } } },
        "instances": [{ "prefab": "t", "fields": ["x"], "rows": [[2.0]] }]
    }"#;
    let scene = validate_scene("prefab.scene.json", json).expect("valid scene");
    let rows = expand_prefab_instances_with_paths(&scene).expect("expands");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "$.instances[0].rows[0]");
    assert_eq!(rows[0].1.components.transform.as_ref().unwrap().x, 2.0);
}

#[test]
fn two_tables_same_prefab_different_headers_are_not_duplicates() {
    let json = r#"{
        "version": 1, "name": "p", "canvas": { "width": 64, "height": 64 },
        "prefabs": { "t": { "components": { "Transform": {} } } },
        "instances": [
            { "prefab": "t", "fields": ["x"], "rows": [[1.0]] },
            { "prefab": "t", "fields": ["y"], "rows": [[1.0]] }
        ]
    }"#;
    assert!(validate_scene("p.scene.json", json).is_ok());
}

#[test]
fn prefab_expanded_rows_count_toward_entity_limit() {
    let rows = vec!["[1.0]"; 100_001].join(",");
    let json = format!(
        r#"{{
        "version": 1, "name": "p", "canvas": {{ "width": 64, "height": 64 }},
        "prefabs": {{ "t": {{ "components": {{ "Transform": {{}} }} }} }},
        "instances": [{{ "prefab": "t", "fields": ["x"], "rows": [{rows}] }}]
    }}"#
    );
    assert!(codes(&json).contains(&"TOO_MANY_ENTITIES".to_owned()));
}
