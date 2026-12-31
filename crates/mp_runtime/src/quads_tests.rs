use super::*;

#[test]
fn quads_into_skips_zero_scale_and_transparent_entities() {
    use mp_schema::TextAlign;

    struct MemoryAssets;
    impl AssetSource for MemoryAssets {
        fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            let text = path.to_string_lossy();
            if text.ends_with(".atlas.json") {
                Ok(br#"{"version":1,"image":"ui.rgba","width":64,"height":64,"frames":{"box":{"x":0,"y":0,"w":32,"h":32}}}"#.to_vec())
            } else if text.ends_with(".msdf.json") {
                Ok(br#"{"version":1,"image":"font.msdf.rgba","width":64,"height":64,"size":48.0,"px_range":4.0,"line_height":48.0,"glyphs":{"A":{"x":0,"y":0,"w":24,"h":32,"advance":28.0,"offset_x":2.0,"offset_y":-30.0}}}"#.to_vec())
            } else {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    text.into_owned(),
                ))
            }
        }
    }

    let scene = Scene {
        version: 1,
        name: "cull".into(),
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 1080,
            height: 2400,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: vec![
            // 1: Zero scale -> skipped even though fill is opaque.
            EntityDef {
                id: Some(1),
                name: None,
                components: Components {
                    transform: Some(Transform {
                        scale_x: 0.0,
                        scale_y: 1.0,
                        ..Transform::default()
                    }),
                    shape_sdf: Some(ShapeSdf {
                        z_layer: 0.0,
                        shape: ShapeKind::Circle,
                        size: [40.0, 40.0],
                        corner_radius: 20.0,
                        fill: [1.0, 1.0, 1.0, 1.0],
                        border: [1.0, 1.0, 1.0, 1.0],
                        border_width: 0.0,
                        shadow_feather: 0.0,
                        shadow_offset: [0.0, 0.0],
                        shadow_strength: 0.0,
                        clip_rect: None,
                    }),
                    ..Components::default()
                },
            },
            // 2: Transparent SDF with no visible border -> skipped.
            EntityDef {
                id: Some(2),
                name: None,
                components: Components {
                    transform: Some(Transform::default()),
                    shape_sdf: Some(ShapeSdf {
                        z_layer: 0.0,
                        shape: ShapeKind::Circle,
                        size: [40.0, 40.0],
                        corner_radius: 20.0,
                        fill: [1.0, 1.0, 1.0, 0.0],
                        border: [1.0, 1.0, 1.0, 1.0],
                        border_width: 0.0,
                        shadow_feather: 0.0,
                        shadow_offset: [0.0, 0.0],
                        shadow_strength: 0.0,
                        clip_rect: None,
                    }),
                    ..Components::default()
                },
            },
            // 3: Hollow border-only SDF (fill alpha = 0, border alpha = 1, width > 0) -> kept.
            EntityDef {
                id: Some(3),
                name: None,
                components: Components {
                    transform: Some(Transform::default()),
                    shape_sdf: Some(ShapeSdf {
                        z_layer: 0.0,
                        shape: ShapeKind::Circle,
                        size: [40.0, 40.0],
                        corner_radius: 20.0,
                        fill: [1.0, 1.0, 1.0, 0.0],
                        border: [0.0, 1.0, 1.0, 1.0],
                        border_width: 4.0,
                        shadow_feather: 0.0,
                        shadow_offset: [0.0, 0.0],
                        shadow_strength: 0.0,
                        clip_rect: None,
                    }),
                    ..Components::default()
                },
            },
            // 4: Transparent SpriteRenderer -> skipped.
            EntityDef {
                id: Some(4),
                name: None,
                components: Components {
                    transform: Some(Transform::default()),
                    sprite_renderer: Some(SpriteRenderer {
                        atlas: "ui.atlas.json".into(),
                        frame: "box".into(),
                        color: [1.0, 1.0, 1.0, 0.0],
                        z_layer: 0.0,
                    }),
                    ..Components::default()
                },
            },
            // 5: Transparent NineSlice -> skipped.
            EntityDef {
                id: Some(5),
                name: None,
                components: Components {
                    transform: Some(Transform::default()),
                    nine_slice: Some(NineSlice {
                        atlas: "ui.atlas.json".into(),
                        frame: "box".into(),
                        border: [4.0; 4],
                        color: [1.0, 1.0, 1.0, 0.0],
                        z_layer: 0.0,
                    }),
                    ..Components::default()
                },
            },
            // 6: Transparent TextMsdf -> skipped.
            EntityDef {
                id: Some(6),
                name: None,
                components: Components {
                    transform: Some(Transform::default()),
                    text_msdf: Some(TextMsdf {
                        font: "font.msdf.json".into(),
                        text: "A".into(),
                        size: 48.0,
                        color: [1.0, 1.0, 1.0, 0.0],
                        z_layer: 0.0,
                        max_width: None,
                        align: TextAlign::Left,
                        dynamic: false,
                    }),
                    ..Components::default()
                },
            },
            // 7: Empty TextMsdf -> skipped.
            EntityDef {
                id: Some(7),
                name: None,
                components: Components {
                    transform: Some(Transform::default()),
                    text_msdf: Some(TextMsdf {
                        font: "font.msdf.json".into(),
                        text: String::new(),
                        size: 48.0,
                        color: [1.0, 1.0, 1.0, 1.0],
                        z_layer: 0.0,
                        max_width: None,
                        align: TextAlign::Left,
                        dynamic: false,
                    }),
                    ..Components::default()
                },
            },
        ],
    };

    let app =
        GameApp::from_scene_with_source(scene, 1, Arc::new(MemoryAssets), "scenes/cull.scene.json")
            .unwrap();
    let quads = app.quads();
    assert_eq!(quads.len(), 1, "only the border-only SDF quad should emit");
    assert_eq!(quads[0].flags[0], QUAD_FLAG_SDF);
}
