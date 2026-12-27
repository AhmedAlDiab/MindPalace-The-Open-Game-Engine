//! Atlas flipbook animations: fixed-capacity frame cycling for entities.
//!
//! Slots are built once from `FlipbookDef`s (cold allocation at scene load);
//! per-tick updates and quad emission are allocation-free.

use std::collections::BTreeMap;

use mp_ecs::MpWorld;
use mp_render_2d::{QuadInstance, frame_uv};
use mp_schema::FlipbookDef;

use crate::{AtlasAsset, StableId};

/// Maximum flipbooks alive at once.
pub const MAX_FLIPBOOKS: usize = 32;
mod clips;
pub use clips::{FlipbookClip, FlipbookClipId, MAX_CLIPS};

#[derive(Clone, Debug)]
struct FlipbookSlot {
    entity: StableId,
    atlas: String,
    frames: Vec<String>,
    fps: f32,
    t: f32,
    looping: bool,
    z_layer: f32,
}

/// Array-backed flipbook pool.
#[derive(Clone, Debug, Default)]
pub struct FlipbookPool {
    slots: Vec<FlipbookSlot>,
    clips: Vec<FlipbookClip>,
    managed: [Option<clips::Managed>; MAX_FLIPBOOKS],
}

impl FlipbookPool {
    /// Build from scene definitions (at most [`MAX_FLIPBOOKS`] are kept).
    pub fn from_defs(defs: &[FlipbookDef]) -> Self {
        let slots = defs
            .iter()
            .filter(|d| d.fps.is_finite() && d.fps > 0. && d.fps <= 3840.)
            .take(MAX_FLIPBOOKS)
            .map(|def| FlipbookSlot {
                entity: StableId(def.entity),
                atlas: def.atlas.clone(),
                frames: def.frames.clone(),
                fps: def.fps,
                t: 0.0,
                looping: def.looping,
                z_layer: def.z_layer,
            })
            .collect();
        Self {
            slots,
            clips: Vec::new(),
            managed: [None; MAX_FLIPBOOKS],
        }
    }

    /// Active.
    pub fn active(&self) -> usize {
        self.slots.len() + self.managed.iter().flatten().count()
    }

    /// Advance every flipbook clock by `dt` seconds.
    pub fn update(&mut self, dt: f32) {
        for slot in &mut self.slots {
            slot.t += dt.max(0.0);
        }
    }

    fn frame_index(&self, slot: &FlipbookSlot) -> usize {
        if slot.frames.is_empty() {
            return 0;
        }
        let idx = (slot.t * slot.fps) as usize;
        if slot.looping {
            idx % slot.frames.len()
        } else {
            idx.min(slot.frames.len() - 1)
        }
    }

    /// Append one sprite quad per flipbook whose entity/atlas/frame resolve.
    pub fn emit_into(
        &self,
        world: &MpWorld,
        atlases: &BTreeMap<String, AtlasAsset>,
        out: &mut Vec<QuadInstance>,
    ) {
        self.emit_managed(world, atlases, out);
        for slot in &self.slots {
            if slot.frames.is_empty() {
                continue;
            }
            let Some(transform) = crate::hierarchy::world_transform(world, slot.entity) else {
                continue;
            };
            if transform.scale_x == 0.0 || transform.scale_y == 0.0 {
                continue;
            }
            let Some(atlas) = atlases.get(&slot.atlas) else {
                continue;
            };
            let frame_name = &slot.frames[self.frame_index(slot)];
            let Some(frame) = atlas.meta.frames.get(frame_name) else {
                continue;
            };
            let Some(uv) = frame_uv(&atlas.meta, frame_name) else {
                continue;
            };
            crate::push_sprite_quad(
                out,
                frame,
                &transform,
                uv,
                [1.0, 1.0, 1.0, 1.0],
                atlas.texture_slot_id,
                slot.z_layer,
            );
        }
    }
}

#[cfg(test)]
mod tests {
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
}
