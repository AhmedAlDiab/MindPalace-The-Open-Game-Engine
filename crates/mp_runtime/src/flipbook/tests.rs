use super::*;
use mp_schema::Transform;
use mp_schema::assets::{AtlasFrame, AtlasMeta};
use std::collections::BTreeMap as Map;

fn pool() -> FlipbookPool {
    FlipbookPool::from_defs(&[FlipbookDef {
        entity: 7,
        atlas: "fx.atlas.json".into(),
        frames: vec!["a".into(), "b".into(), "c".into()],
        fps: 10.0,
        looping: true,
        z_layer: 1.0,
    }])
}

#[test]
fn flipbook_from_defs_rejects_or_clamps_invalid_fps() {
    for fps in [f32::NAN, f32::INFINITY, -1., 0., 3841.] {
        let defs = [FlipbookDef {
            entity: 1,
            atlas: "a".into(),
            frames: vec!["b".into()],
            fps,
            looping: true,
            z_layer: 0.,
        }];
        assert_eq!(FlipbookPool::from_defs(&defs).active(), 0);
    }
}

#[test]
fn frame_index_advances_and_wraps_when_looping() {
    let mut pool = pool();
    assert_eq!(pool.frame_index(&pool.slots[0]), 0);
    pool.update(0.15);
    assert_eq!(pool.frame_index(&pool.slots[0]), 1);
    pool.update(0.2);
    assert_eq!(
        pool.frame_index(&pool.slots[0]),
        0,
        "wraps after last frame"
    );
}

#[test]
fn non_looping_holds_last_frame() {
    let mut pool = FlipbookPool::from_defs(&[FlipbookDef {
        entity: 7,
        atlas: "fx.atlas.json".into(),
        frames: vec!["a".into(), "b".into()],
        fps: 10.0,
        looping: false,
        z_layer: 0.0,
    }]);
    pool.update(10.0);
    assert_eq!(pool.frame_index(&pool.slots[0]), 1);
}

#[test]
fn emit_produces_sprite_quad() {
    let mut world = MpWorld::new();
    let id = StableId(7);
    let entity = world.spawn_with_id(id).unwrap();
    world
        .world_mut()
        .insert_one(
            entity,
            Transform {
                x: 10.0,
                y: 20.0,
                scale_x: 2.0,
                scale_y: 1.0,
                ..Transform::default()
            },
        )
        .unwrap();
    let meta = AtlasMeta {
        version: 1,
        image: "fx.rgba".into(),
        width: 64,
        height: 64,
        frames: Map::from([("a".to_string(), AtlasFrame::new(0, 0, 16, 8))]),
        filter: Default::default(),
    };
    let atlases = Map::from([(
        "fx.atlas.json".to_string(),
        AtlasAsset {
            reference: "fx.atlas.json".into(),
            meta_path: "fx.atlas.json".into(),
            image_path: "fx.rgba".into(),
            meta,
            texture_slot_id: 3,
        },
    )]);
    let pool = pool();
    let mut out = Vec::new();
    pool.emit_into(&world, &atlases, &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].atlas_id(), 3);
    assert_eq!(out[0].z_layer(), 1.0);
}

#[test]
fn trimmed_frames_place_by_the_source_rectangle() {
    let mut world = MpWorld::new();
    let id = StableId(7);
    let entity = world.spawn_with_id(id).unwrap();
    world
        .world_mut()
        .insert_one(
            entity,
            Transform {
                x: 10.0,
                y: 20.0,
                scale_x: 2.0,
                scale_y: 1.0,
                ..Transform::default()
            },
        )
        .unwrap();
    let meta = AtlasMeta {
        version: 1,
        image: "fx.rgba".into(),
        width: 64,
        height: 64,
        frames: Map::from([(
            "a".to_string(),
            AtlasFrame {
                x: 0,
                y: 0,
                w: 20,
                h: 10,
                source_w: Some(40),
                source_h: Some(30),
                trim_x: Some(6),
                trim_y: Some(4),
            },
        )]),
        filter: Default::default(),
    };
    let atlases = Map::from([(
        "fx.atlas.json".to_string(),
        AtlasAsset {
            reference: "fx.atlas.json".into(),
            meta_path: "fx.atlas.json".into(),
            image_path: "fx.rgba".into(),
            meta,
            texture_slot_id: 3,
        },
    )]);
    let pool = pool();
    let mut out = Vec::new();
    pool.emit_into(&world, &atlases, &mut out);
    assert_eq!(out.len(), 1);
    // dx = (6 + 10 - 20) * 2 = -8, dy = (4 + 5 - 15) * 1 = -6.
    assert_eq!(out[0].model_matrix[12], 2.0);
    assert_eq!(out[0].model_matrix[13], 14.0);
    // Half extents stay the trimmed frame (20x10) at scale (2,1).
    assert_eq!(out[0].model_matrix[0], 20.0);
    assert_eq!(out[0].model_matrix[5], 5.0);
}

#[test]
fn looping_flipbook_wraps_clock_for_long_sessions() {
    let mut pool = pool();
    let period = pool.slots[0].frames.len() as f32 / pool.slots[0].fps;
    pool.update(1_000_000.0);
    assert!(pool.slots[0].t >= 0.0 && pool.slots[0].t < period);
    let idx0 = pool.frame_index(&pool.slots[0]);
    pool.update(0.11);
    let idx1 = pool.frame_index(&pool.slots[0]);
    assert_ne!(idx0, idx1);
}
