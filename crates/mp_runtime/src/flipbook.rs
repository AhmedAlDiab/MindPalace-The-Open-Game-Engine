//! Atlas flipbook animations: fixed-capacity frame cycling for entities.
//!
//! Slots are built once from `FlipbookDef`s (cold allocation at scene load);
//! per-tick updates and quad emission are allocation-free.

use std::collections::BTreeMap;

use mp_ecs::MpWorld;
use mp_render_2d::{QuadInstance, frame_uv};
use mp_schema::FlipbookDef;

use crate::{AtlasAsset, StableId};

/// Maximum flipbooks alive at once (re-exported from [`mp_schema::MAX_FLIPBOOKS`]).
pub const MAX_FLIPBOOKS: usize = mp_schema::MAX_FLIPBOOKS;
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
        let step = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        for slot in &mut self.slots {
            slot.t += step;
            if slot.looping && slot.fps > 0.0 && !slot.frames.is_empty() {
                let period = slot.frames.len() as f32 / slot.fps;
                if period.is_finite() && period > 0.0 {
                    slot.t = slot.t.rem_euclid(period);
                }
            }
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
                false,
                0,
                [0.0; 4],
            );
        }
    }
}

#[cfg(test)]
#[path = "flipbook/tests.rs"]
mod tests;
