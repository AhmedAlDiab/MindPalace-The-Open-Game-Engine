use mp_tools::scene_patch::{apply_patch, parse_pointer, set_value, values_equal};
use serde_json::json;

fn doc() -> serde_json::Value {
    json!({
        "name": "game",
        "canvas": { "width": 1080, "background": [0, 0, 0, 1] },
        "root_entities": [
            { "id": 9007199254740993u64, "name": "player", "components": { "Transform": { "x": 1 } } },
            { "id": 2, "name": "card", "components": {} }
        ]
    })
}

#[test]
fn add_replace_remove_and_test_apply_in_order() {
    let mut value = doc();
    let patch = json!([
        { "op": "test", "path": "/root_entities/0/id", "value": 9007199254740993u64 },
        { "op": "replace", "path": "/root_entities/0/components/Transform/x", "value": 42 },
        { "op": "add", "path": "/root_entities/1/components/Collider2d", "value": { "shape": "circle" } },
        { "op": "add", "path": "/root_entities/-", "value": { "id": 3, "name": "orb", "components": {} } },
        { "op": "remove", "path": "/root_entities/1/name" }
    ]);
    apply_patch(&mut value, &patch).unwrap();
    assert_eq!(
        value["root_entities"][0]["components"]["Transform"]["x"],
        42
    );
    assert_eq!(
        value["root_entities"][1]["components"]["Collider2d"]["shape"],
        "circle"
    );
    assert!(value["root_entities"][1].get("name").is_none());
    assert_eq!(value["root_entities"][2]["name"], "orb");
}

#[test]
fn numeric_test_is_exact_beyond_float_precision() {
    let mut value = doc();
    // 9007199254740993 is not representable exactly as f64 (it rounds to ...992).
    let wrong =
        json!([{ "op": "test", "path": "/root_entities/0/id", "value": 9007199254740992u64 }]);
    assert!(apply_patch(&mut value, &wrong).is_err());
    assert!(values_equal(&json!(1), &json!(1.0)));
    assert!(values_equal(&json!(100), &json!(1e2)));
    assert!(!values_equal(
        &json!(9007199254740993u64),
        &json!(9007199254740992u64)
    ));
}

#[test]
fn strict_pointers_reject_bad_escapes_indices_and_ops() {
    assert_eq!(parse_pointer("/a~1b/~0").unwrap(), vec!["a/b", "~"]);
    assert!(parse_pointer("a/b").is_err());
    assert!(parse_pointer("/a~2").is_err());
    let mut value = doc();
    for patch in [
        json!([{ "op": "move", "path": "/name", "value": "x" }]),
        json!([{ "op": "replace", "path": "/root_entities/01/name", "value": "x" }]),
        json!([{ "op": "remove", "path": "/missing" }]),
        json!([{ "op": "replace", "path": "/name" }]),
        json!([{ "op": "add", "path": "/name", "value": "x", "from": "/canvas" }]),
        json!([{ "op": "test", "path": "/name", "value": "other" }]),
        json!({ "op": "add", "path": "/name", "value": "x" }),
    ] {
        assert!(apply_patch(&mut value, &patch).is_err(), "{patch}");
        assert_eq!(
            value,
            doc(),
            "failed patches must not partially apply to a clone caller"
        );
    }
}

#[test]
fn failed_multi_operation_patch_rolls_back_atomically() {
    let mut value = doc();
    let patch = json!([
        { "op": "replace", "path": "/name", "value": "mutated" },
        { "op": "add", "path": "/root_entities/-", "value": { "id": 3, "name": "temp", "components": {} } },
        { "op": "test", "path": "/name", "value": "wrong" }
    ]);
    assert!(apply_patch(&mut value, &patch).is_err());
    assert_eq!(value, doc());
}

#[test]
fn set_value_upserts_objects_and_appends_arrays() {
    let mut value = doc();
    set_value(
        &mut value,
        &parse_pointer("/root_entities/1/components/Transform").unwrap(),
        json!({ "x": 5 }),
    )
    .unwrap();
    set_value(
        &mut value,
        &parse_pointer("/root_entities/0/components/Transform/x").unwrap(),
        json!(7),
    )
    .unwrap();
    set_value(
        &mut value,
        &parse_pointer("/root_entities/-").unwrap(),
        json!({ "id": 4 }),
    )
    .unwrap();
    assert_eq!(value["root_entities"][1]["components"]["Transform"]["x"], 5);
    assert_eq!(value["root_entities"][0]["components"]["Transform"]["x"], 7);
    assert_eq!(value["root_entities"][2]["id"], 4);
    assert!(
        set_value(
            &mut value,
            &parse_pointer("/missing/deep").unwrap(),
            json!(1)
        )
        .is_err()
    );
}
