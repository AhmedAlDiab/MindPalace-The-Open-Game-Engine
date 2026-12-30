//! Integration tests for batched Tilemap rendering and deterministic tile collision.

use std::collections::BTreeMap;

use mp_core::{Aabb2d, Ray2d, StableId, raycast_aabb};
use mp_render_2d::{HeadlessRenderer, QuadBatch, emit_tilemap_quads};
use mp_runtime::prelude::*;
use mp_runtime::tilemap::{query_aabb, raycast_solid, resolve_aabb_move, tile_at};
use mp_schema::assets::{AtlasFrame, AtlasMeta};
use mp_schema::validate_scene;

fn solid_scene() -> mp_schema::Scene {
    validate_scene(
        "tilemap.scene.json",
        r#"{
  "version": 1,
  "name": "tm_test",
  "canvas": { "width": 160, "height": 120, "background": [0.0, 0.0, 0.0, 1.0] },
  "root_entities": [{
    "id": 1,
    "name": "map",
    "components": {
      "Transform": { "x": 16, "y": 16, "scale_x": 1, "scale_y": 1 },
      "Tilemap": {
        "tile_size": [16, 16],
        "z_layer": 1.0,
        "legend": {
          "W": { "color": [1.0, 0.0, 0.0, 1.0], "solid": true, "tag": 42 },
          "F": { "color": [0.0, 0.0, 1.0, 1.0], "solid": false, "tag": 1 }
        },
        "rows": [
          "WWWWW",
          "W...W",
          "W.F.W",
          "WWWWW"
        ]
      }
    }
  }]
}"#,
    )
    .unwrap()
}

#[test]
fn tilemap_batches_into_one_draw_range_and_culls() {
    let mut frames = BTreeMap::new();
    frames.insert(
        "wall".to_owned(),
        AtlasFrame {
            x: 0,
            y: 0,
            w: 16,
            h: 16,
            source_w: None,
            source_h: None,
            trim_x: None,
            trim_y: None,
        },
    );
    let meta = AtlasMeta {
        version: 1,
        image: "tiles.rgba".into(),
        width: 16,
        height: 16,
        frames,
        filter: Default::default(),
    };
    let mut legend = BTreeMap::new();
    legend.insert(
        "W".into(),
        TileDef {
            frame: Some("wall".into()),
            color: Some([1.0, 1.0, 1.0, 1.0]),
            solid: true,
            tag: 1,
        },
    );
    let tm = Tilemap {
        atlas: Some("tiles.atlas.json".into()),
        tile_size: [16.0, 16.0],
        z_layer: 0.0,
        legend,
        rows: vec!["WWWW".into(), "W..W".into(), "WWWW".into()],
    };
    let mut batch = QuadBatch::with_capacity(32);
    emit_tilemap_quads(
        &tm,
        [0.0, 0.0],
        [1.0, 1.0],
        Some((&meta, 3)),
        None,
        batch.instances_vec_mut(),
    );
    assert_eq!(batch.len(), 10);
    assert_eq!(batch.draw_ranges().len(), 1);

    // View bounds covering only the top-left 2x2 tiles culls to 3 tiles.
    batch.clear();
    emit_tilemap_quads(
        &tm,
        [0.0, 0.0],
        [1.0, 1.0],
        Some((&meta, 3)),
        Some([0.0, 0.0, 31.0, 31.0]),
        batch.instances_vec_mut(),
    );
    assert_eq!(batch.len(), 3);
    assert_eq!(batch.draw_ranges().len(), 1);
}

#[test]
fn headless_render_draws_solid_tilemap_pixels() {
    let app = GameApp::from_scene(solid_scene(), 42).unwrap();
    let mut quads = Vec::new();
    app.quads_into(&mut quads);
    assert!(!quads.is_empty());
    let mut renderer = HeadlessRenderer::new(160, 120).expect("headless renderer");
    renderer.render(
        Color::new(0.0, 0.0, 0.0, 1.0),
        &quads,
        (160, 120),
        app.camera_view(),
        None,
    );
    let pixels = renderer.read_rgba().expect("read_rgba");
    // Tile (0,0) spans [16..32, 16..32] -> sample center (24, 24) should be red.
    let idx = (24 * 160 + 24) * 4;
    assert!(
        pixels[idx] > 200 && pixels[idx + 2] < 40,
        "expected red wall pixel"
    );
    // Empty air tile (1,1) spans [32..48, 32..48] -> sample (40, 40) should be black.
    let air = (40 * 160 + 40) * 4;
    assert!(
        pixels[air] < 20 && pixels[air + 2] < 20,
        "expected black air pixel"
    );
}

#[test]
fn collision_queries_dda_safeguards_slide_and_reload_parity() {
    let scene = solid_scene();
    let tm = scene.root_entities[0].components.tilemap.clone().unwrap();
    let tr = scene.root_entities[0].components.transform.clone().unwrap();

    // tile_at & is_solid_at
    assert_eq!(tile_at(&tm, &tr, [20.0, 20.0]).unwrap().tag, 42);
    assert!(tile_at(&tm, &tr, [20.0, 20.0]).unwrap().solid);
    assert!(!tile_at(&tm, &tr, [40.0, 40.0]).unwrap().solid);
    assert_eq!(tile_at(&tm, &tr, [-10.0, 20.0]), None);
    assert_eq!(tile_at(&tm, &tr, [f32::NAN, 20.0]), None);

    // query_aabb
    let mut hits = Vec::new();
    let n = query_aabb(
        &tm,
        &tr,
        Aabb2d::new([16.0, 16.0], [40.0, 40.0]),
        true,
        &mut hits,
    );
    assert_eq!(n, 3); // (0,0), (1,0), (0,1)

    // DDA raycast safeguards
    assert_eq!(
        raycast_solid(&tm, &tr, Ray2d::new([40.0, 40.0], [0.0, 0.0], 100.0), 100.0),
        None
    );
    assert_eq!(
        raycast_solid(
            &tm,
            &tr,
            Ray2d::new([f32::NAN, 40.0], [1.0, 0.0], 100.0),
            100.0
        ),
        None
    );
    assert_eq!(
        raycast_solid(&tm, &tr, Ray2d::new([40.0, 40.0], [1.0, 0.0], 100.0), -1.0),
        None
    );
    // Starting inside solid wall returns distance 0 immediately.
    let inside =
        raycast_solid(&tm, &tr, Ray2d::new([20.0, 20.0], [1.0, 0.0], 100.0), 100.0).unwrap();
    assert_eq!(inside.distance, 0.0);
    assert_eq!(inside.col, 0);

    // Parity against brute-force raycast_aabb from open cell center (40, 40) heading east.
    let ray = Ray2d::new([40.0, 40.0], [1.0, 0.0], 200.0);
    let dda = raycast_solid(&tm, &tr, ray, 200.0).unwrap();
    let mut all = Vec::new();
    query_aabb(
        &tm,
        &tr,
        Aabb2d::new([0.0, 0.0], [200.0, 200.0]),
        true,
        &mut all,
    );
    let brute = all
        .iter()
        .filter_map(|h| raycast_aabb(&ray, &h.cell_aabb).map(|hit| (hit.t, h)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap();
    assert!((dda.distance - brute.0).abs() < 0.05);
    assert_eq!((dda.col, dda.row), (brute.1.col, brute.1.row));

    // resolve_aabb_move slides along north wall when pushing diagonally up-right.
    let (moved, hits_xy) = resolve_aabb_move(
        &tm,
        &tr,
        Aabb2d::new([34.0, 34.0], [46.0, 46.0]),
        [10.0, -10.0],
    );
    assert!(hits_xy[1] && !hits_xy[0]);
    assert!((moved[0] - 10.0).abs() < 1e-4);
    assert!((moved[1] + 2.0).abs() < 1e-4); // stops flush at y = 32.0

    // Stationary zero-delta axes never report a collision hit even when overlapping a solid cell.
    let (still, still_hits) = resolve_aabb_move(
        &tm,
        &tr,
        Aabb2d::new([16.0, 16.0], [28.0, 28.0]),
        [0.0, 0.0],
    );
    assert_eq!(still, [0.0, 0.0]);
    assert_eq!(still_hits, [false, false]);

    // GameApp wrappers + reload parity.
    let mut app = GameApp::from_scene(scene.clone(), 42).unwrap();
    assert!(app.tilemap_is_solid(StableId(1), [20.0, 20.0]));
    app.reload_scene(scene).unwrap();
    assert!(app.tilemap_is_solid(StableId(1), [20.0, 20.0]));
}
