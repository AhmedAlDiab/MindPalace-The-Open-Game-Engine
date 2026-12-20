//! Verifies tabular prefab instancing produces the exact same `state_hash` as hand-expanded entities.

use mp_runtime::GameApp;
use mp_schema::validate_scene;

#[test]
fn prefab_instances_match_hand_expanded_state_hash() {
    let tabular = r#"{
        "version": 1,
        "name": "parity",
        "canvas": { "width": 200, "height": 200 },
        "prefabs": {
            "box": {
                "components": {
                    "Transform": { "x": 0.0, "y": 0.0 },
                    "ShapeSdf": { "shape": "rounded_rect", "size": [20.0, 20.0], "fill": [0.2, 0.4, 0.8, 1.0] }
                }
            }
        },
        "instances": [{
            "prefab": "box",
            "fields": ["id", "name", "x", "y"],
            "rows": [
                [1, "a", 10.0, 20.0],
                [2, "b", 50.0, 20.0]
            ]
        }]
    }"#;
    let expanded = r#"{
        "version": 1,
        "name": "parity",
        "canvas": { "width": 200, "height": 200 },
        "root_entities": [
            {
                "id": 1, "name": "a",
                "components": {
                    "Transform": { "x": 10.0, "y": 20.0 },
                    "ShapeSdf": { "shape": "rounded_rect", "size": [20.0, 20.0], "fill": [0.2, 0.4, 0.8, 1.0] }
                }
            },
            {
                "id": 2, "name": "b",
                "components": {
                    "Transform": { "x": 50.0, "y": 20.0 },
                    "ShapeSdf": { "shape": "rounded_rect", "size": [20.0, 20.0], "fill": [0.2, 0.4, 0.8, 1.0] }
                }
            }
        ]
    }"#;
    let a = GameApp::from_scene(validate_scene("tab.json", tabular).unwrap(), 42).unwrap();
    let b = GameApp::from_scene(validate_scene("exp.json", expanded).unwrap(), 42).unwrap();
    assert_eq!(a.snapshot().state_hash, b.snapshot().state_hash);
}
