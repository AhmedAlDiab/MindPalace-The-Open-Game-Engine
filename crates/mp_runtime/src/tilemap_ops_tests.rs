//! Unit tests for runtime tilemap mutation and automatic Y-sorting.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Arc;

use mp_core::StableId;
use mp_platform::AssetSource;
use mp_schema::{
    Canvas, Components, EntityDef, SCENE_VERSION, Scene, SpriteOptions, SpriteRenderer, TileDef,
    Tilemap, Transform,
};

use crate::GameApp;
use crate::collision::CollisionWorld;

use super::y_sort_depth;

fn base_scene() -> Scene {
    Scene {
        version: SCENE_VERSION,
        name: "tilemap-ops".into(),
        demo_motion: false,
        canvas: Canvas {
            width: 320,
            height: 240,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: Vec::new(),
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: BTreeMap::new(),
        instances: Vec::new(),
    }
}

#[test]
fn set_tile_and_tile_at_update_collision_world_and_validate_bounds() {
    let mut legend = BTreeMap::new();
    legend.insert(
        "#".to_owned(),
        TileDef {
            solid: true,
            ..TileDef::default()
        },
    );
    let mut scene = base_scene();
    scene.root_entities.push(EntityDef {
        id: Some(1),
        name: Some("map".into()),
        components: Components {
            transform: Some(Transform::default()),
            tilemap: Some(Tilemap {
                atlas: None,
                tile_size: [16.0, 16.0],
                z_layer: 0.0,
                legend,
                rows: vec!["...".into(), "...".into()],
            }),
            ..Components::default()
        },
    });
    let mut app = GameApp::from_scene(scene, 7).expect("app");
    let map_id = StableId(1);

    assert_eq!(app.tile_at(map_id, 1, 1), Some('.'));
    assert_eq!(app.tile_at(map_id, 3, 1), None);
    assert_eq!(app.tile_at(map_id, 1, 2), None);

    // Invalid inputs rejected cleanly without corrupting row lengths.
    assert!(!app.set_tile(map_id, 3, 0, '#'));
    assert!(!app.set_tile(map_id, 0, 2, '#'));
    assert!(!app.set_tile(map_id, 0, 0, '\n'));
    assert!(!app.set_tile(map_id, 0, 0, '界'));
    assert!(!app.set_tile(StableId(99), 0, 0, '#'));

    // Toggle tile (1, 1) to solid wall and rebuild CollisionWorld.
    let mut world = CollisionWorld::new();
    let mut hits = Vec::new();
    let probe = mp_core::Aabb2d {
        min: [18.0, 18.0],
        max: [22.0, 22.0],
    };
    world.rebuild_from_app(&app);
    world.query_aabb(&probe, u32::MAX, &mut hits);
    assert!(hits.is_empty());
    assert!(!app.tilemap_is_solid(map_id, [20.0, 20.0]));

    assert!(app.set_tile(map_id, 1, 1, '#'));
    assert_eq!(app.tile_at(map_id, 1, 1), Some('#'));
    world.rebuild_from_app(&app);
    world.query_aabb(&probe, u32::MAX, &mut hits);
    assert!(app.tilemap_is_solid(map_id, [20.0, 20.0]));

    // Toggle back to passable floor.
    assert!(app.set_tile(map_id, 1, 1, '.'));
    assert_eq!(app.tile_at(map_id, 1, 1), Some('.'));
    hits.clear();
    world.rebuild_from_app(&app);
    world.query_aabb(&probe, u32::MAX, &mut hits);
    assert!(hits.is_empty());
    assert!(!app.tilemap_is_solid(map_id, [20.0, 20.0]));
}

struct DualAtlasSource;

impl AssetSource for DualAtlasSource {
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        let name = path.to_string_lossy();
        let json = if name.contains("a.atlas.json") {
            r#"{"image":"a.rgba","width":8,"height":8,"frames":{"sp":{"x":0,"y":0,"w":8,"h":8}}}"#
        } else if name.contains("b.atlas.json") {
            r#"{"image":"b.rgba","width":8,"height":8,"frames":{"sp":{"x":0,"y":0,"w":8,"h":8}}}"#
        } else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "not found"));
        };
        Ok(json.as_bytes().to_vec())
    }
}

#[test]
fn apply_y_sort_preserves_additive_and_orders_cross_atlas_sprites() {
    let mut scene = base_scene();
    // Sprite 1 (atlas A) is lower in Y (drawn first / behind).
    scene.root_entities.push(EntityDef {
        id: Some(1),
        name: Some("back".into()),
        components: Components {
            transform: Some(Transform {
                x: 10.0,
                y: 20.0,
                ..Transform::default()
            }),
            sprite_renderer: Some(SpriteRenderer {
                atlas: "a.atlas.json".into(),
                frame: "sp".into(),
                color: [1.0, 1.0, 1.0, 1.0],
                z_layer: 1.0,
            }),
            sprite_options: Some(SpriteOptions {
                additive: true,
                depth_hint: 0,
                ..SpriteOptions::default()
            }),
            ..Components::default()
        },
    });
    // Sprite 2 (atlas B) is higher in Y (drawn second / in front), without initial SpriteOptions.
    scene.root_entities.push(EntityDef {
        id: Some(2),
        name: Some("front".into()),
        components: Components {
            transform: Some(Transform {
                x: 10.0,
                y: 50.0,
                ..Transform::default()
            }),
            sprite_renderer: Some(SpriteRenderer {
                atlas: "b.atlas.json".into(),
                frame: "sp".into(),
                color: [1.0, 1.0, 1.0, 1.0],
                z_layer: 1.0,
            }),
            ..Components::default()
        },
    });
    let mut app =
        GameApp::from_scene_with_source(scene, 7, Arc::new(DualAtlasSource), "main.scene.json")
            .expect("app");

    assert_eq!(y_sort_depth(f32::NAN, 1.0), 0);
    assert_eq!(y_sort_depth(10.0, f32::INFINITY), 0);
    assert_eq!(y_sort_depth(12.6, 10.0), 126);

    let updated = app.apply_y_sort(&[StableId(1), StableId(2), StableId(99)], 10.0);
    assert_eq!(updated, 2);

    let opts1 = *app.world().get::<&SpriteOptions>(StableId(1)).unwrap();
    assert!(opts1.additive, "existing additive flag must be preserved");
    assert_eq!(opts1.depth_hint, 200);

    let opts2 = *app.world().get::<&SpriteOptions>(StableId(2)).unwrap();
    assert!(!opts2.additive);
    assert_eq!(opts2.depth_hint, 500);

    let mut quads = Vec::new();
    app.quads_into(&mut quads);
    assert_eq!(quads.len(), 2);
    assert_eq!(quads[0].model_matrix[13], 20.0);
    assert_eq!(quads[1].model_matrix[13], 50.0);
}
