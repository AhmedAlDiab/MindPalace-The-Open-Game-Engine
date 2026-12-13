//! Cold clip registration and fixed managed render slots.
use super::*;
use crate::motion::MotionError;
pub const MAX_CLIPS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlipbookClipId(pub(crate) u8);
#[derive(Clone, Debug)]
pub struct FlipbookClip {
    pub atlas: String,
    pub frames: Vec<String>,
    pub fps: f32,
    pub looping: bool,
    pub z_layer: f32,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Managed {
    pub entity: StableId,
    pub clip: FlipbookClipId,
    pub frame: usize,
}
impl FlipbookPool {
    /// Registration is a cold operation; playback never clones clip strings.
    pub fn register_clip(&mut self, clip: FlipbookClip) -> Result<FlipbookClipId, MotionError> {
        if clip.frames.is_empty()
            || clip.frames.len() > usize::from(u16::MAX)
            || !clip.fps.is_finite()
            || clip.fps <= 0.
            || clip.fps > 3840.
            || !clip.z_layer.is_finite()
        {
            return Err(MotionError::InvalidClip);
        }
        if self.clips.len() == MAX_CLIPS {
            return Err(MotionError::Capacity);
        }
        let id = FlipbookClipId(self.clips.len() as u8);
        self.clips.push(clip);
        Ok(id)
    }
    pub fn clip(&self, id: FlipbookClipId) -> Option<&FlipbookClip> {
        self.clips.get(usize::from(id.0))
    }
    pub(crate) fn reserve(
        &mut self,
        entity: StableId,
        clip: FlipbookClipId,
    ) -> Result<usize, MotionError> {
        if self.clip(clip).is_none() {
            return Err(MotionError::InvalidClip);
        }
        if self.active() >= MAX_FLIPBOOKS {
            return Err(MotionError::Capacity);
        }
        let index = self
            .managed
            .iter()
            .position(Option::is_none)
            .ok_or(MotionError::Capacity)?;
        self.managed[index] = Some(Managed {
            entity,
            clip,
            frame: 0,
        });
        Ok(index)
    }
    pub(crate) fn release(&mut self, index: usize) {
        self.managed[index] = None;
    }
    pub(crate) fn show(&mut self, index: usize, clip: FlipbookClipId, frame: usize) {
        if let Some(slot) = &mut self.managed[index] {
            slot.clip = clip;
            slot.frame = frame;
        }
    }
    pub(super) fn emit_managed(
        &self,
        world: &MpWorld,
        atlases: &BTreeMap<String, AtlasAsset>,
        out: &mut Vec<QuadInstance>,
    ) {
        for slot in self.managed.iter().flatten() {
            let Some(clip) = self.clip(slot.clip) else {
                continue;
            };
            let Some(transform) = crate::hierarchy::world_transform(world, slot.entity) else {
                continue;
            };
            if transform.scale_x == 0. || transform.scale_y == 0. {
                continue;
            }
            let Some(atlas) = atlases.get(&clip.atlas) else {
                continue;
            };
            let name = &clip.frames[slot.frame];
            let (Some(frame), Some(uv)) =
                (atlas.meta.frames.get(name), frame_uv(&atlas.meta, name))
            else {
                continue;
            };
            crate::push_sprite_quad(
                out,
                frame,
                &transform,
                uv,
                [1.; 4],
                atlas.texture_slot_id,
                clip.z_layer,
            );
        }
    }
}
