use mp_runtime::prelude::*;

fn scene(entities: &str) -> mp_schema::Scene {
    serde_json::from_str(&format!(
        r#"{{
            "version": 1,
            "name": "screen-space",
            "canvas": {{ "width": 200, "height": 200 }},
            "root_entities": {entities}
        }}"#
    ))
    .expect("scene parses")
}

#[test]
fn screen_space_marks_every_rule_for_the_entity() {
    let scene = scene(
        r#"[
            {
                "id": 1,
                "components": {
                    "Transform": { "x": 40.0, "y": 40.0 },
                    "ShapeSdf": {
                        "shape": "rounded_rect",
                        "size": [20.0, 20.0],
                        "fill": [1.0, 0.0, 0.0, 1.0]
                    },
                    "ScreenSpace": {}
                }
            },
            {
                "id": 2,
                "components": {
                    "Transform": { "x": 120.0, "y": 120.0 },
                    "ShapeSdf": {
                        "shape": "rounded_rect",
                        "size": [20.0, 20.0],
                        "fill": [0.0, 1.0, 0.0, 1.0]
                    }
                }
            }
        ]"#,
    );
    let app = GameApp::from_scene(scene, 1).unwrap();
    let quads = app.quads();
    assert_eq!(quads.len(), 2);
    let screen_space = quads
        .iter()
        .filter(|quad| quad.flags[3] & 1 != 0)
        .collect::<Vec<_>>();
    assert_eq!(screen_space.len(), 1);
    // The screen-space entity is centred at (40, 40).
    assert_eq!(screen_space[0].model_matrix[12], 40.0);
    assert_eq!(screen_space[0].model_matrix[13], 40.0);
    let world = quads.iter().find(|quad| quad.flags[3] & 1 == 0).unwrap();
    assert_eq!(world.model_matrix[12], 120.0);
    assert_eq!(world.model_matrix[13], 120.0);
}

#[test]
fn clip_rect_marks_shape_quad_and_defaults_clear() {
    let scene = scene(
        r#"[
            {
                "id": 1,
                "components": {
                    "Transform": { "x": 40.0, "y": 40.0 },
                    "ShapeSdf": {
                        "shape": "rounded_rect",
                        "size": [20.0, 20.0],
                        "fill": [1.0, 1.0, 1.0, 1.0],
                        "clip_rect": [10.0, 20.0, 30.0, 40.0]
                    }
                }
            },
            {
                "id": 2,
                "components": {
                    "Transform": { "x": 120.0, "y": 120.0 },
                    "ShapeSdf": {
                        "shape": "rounded_rect",
                        "size": [20.0, 20.0],
                        "fill": [1.0, 1.0, 1.0, 1.0]
                    }
                }
            }
        ]"#,
    );
    let app = GameApp::from_scene(scene, 1).unwrap();
    let quads = app.quads();
    assert_eq!(quads.len(), 2);
    let clipped = quads.iter().find(|quad| quad.flags[3] & 2 != 0).unwrap();
    assert_eq!(clipped.clip_rect, [10.0, 20.0, 30.0, 40.0]);
    assert_eq!(clipped.model_matrix[12], 40.0);
    let plain = quads.iter().find(|quad| quad.flags[3] & 2 == 0).unwrap();
    assert_eq!(plain.clip_rect, [0.0; 4]);
    assert_eq!(plain.model_matrix[12], 120.0);
}
