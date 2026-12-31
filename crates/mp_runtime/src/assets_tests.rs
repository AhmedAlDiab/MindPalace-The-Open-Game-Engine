use super::*;

#[test]
fn reload_keeps_the_slot_of_an_atlas_that_stays_loaded() {
    struct AtlasSource;
    impl AssetSource for AtlasSource {
        fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            let text = path.to_string_lossy();
            let image = if text.ends_with("a.atlas.json") {
                "a.rgba"
            } else if text.ends_with("b.atlas.json") {
                "b.rgba"
            } else {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    text.into_owned(),
                ));
            };
            Ok(
                format!(r#"{{"version":1,"image":"{image}","width":8,"height":8,"frames":{{}}}}"#)
                    .into_bytes(),
            )
        }
    }

    fn sprite_scene(second: bool) -> Scene {
        let mut entities = vec![EntityDef {
            id: Some(1),
            name: None,
            components: Components {
                transform: Some(Transform::default()),
                sprite_renderer: Some(SpriteRenderer {
                    atlas: "b.atlas.json".into(),
                    frame: "f".into(),
                    color: [1.0; 4],
                    z_layer: 0.0,
                }),
                ..Components::default()
            },
        }];
        if second {
            entities.push(EntityDef {
                id: Some(2),
                name: None,
                components: Components {
                    transform: Some(Transform::default()),
                    sprite_renderer: Some(SpriteRenderer {
                        atlas: "a.atlas.json".into(),
                        frame: "f".into(),
                        color: [1.0; 4],
                        z_layer: 0.0,
                    }),
                    ..Components::default()
                },
            });
        }
        Scene {
            version: 1,
            name: "slots".into(),
            demo_motion: false,
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
            canvas: Canvas {
                width: 100,
                height: 100,
                background: [0.0; 4],
            },
            root_entities: entities,
        }
    }

    let source: Arc<dyn AssetSource> = Arc::new(AtlasSource);
    let mut app =
        GameApp::from_scene_with_source(sprite_scene(false), 1, source, "scenes/slots.scene.json")
            .unwrap();
    assert_eq!(app.atlases["b.atlas.json"].texture_slot_id, 1);

    // The added atlas sorts before `b`, so a naive alphabetical allocator
    // would move `b` to slot 2 and desynchronise the GPU binding.
    app.reload_scene(sprite_scene(true)).unwrap();
    assert_eq!(
        app.atlases["b.atlas.json"].texture_slot_id, 1,
        "a still-loaded atlas must keep its GPU slot id"
    );
    assert_eq!(app.atlases["a.atlas.json"].texture_slot_id, 2);
}
