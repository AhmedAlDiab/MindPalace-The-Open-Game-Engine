//! Fixed-capacity tweens for `StableId` entities.
//!
//! Every slot lives in one array, so starting, stepping and applying a tween
//! never allocates. Values are written to the caller's slice and, for the
//! transform properties, straight into the ECS.

use mp_core::Easing;
use mp_ecs::MpWorld;
use mp_schema::{NineSlice, ShapeSdf, SpriteRenderer, Transform};

use crate::StableId;

mod script;

/// Maximum tweens alive at once.
pub const MAX_TWEENS: usize = 256;

/// Which component field a tween drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TweenProperty {
    /// Position variant.
    Position,
    /// Scale variant.
    Scale,
    /// Rotation variant.
    Rotation,
    /// Color variant.
    Color,
    /// Alpha variant.
    Alpha,
}

/// One value produced by [`TweenPool::apply_into`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenWrite {
    /// Identifier.
    pub id: StableId,
    /// Property.
    pub property: TweenProperty,
    /// Value.
    pub value: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
struct TweenSlot {
    active: bool,
    dirty: bool,
    script_owned: bool,
    id: StableId,
    property: TweenProperty,
    from: [f32; 4],
    to: [f32; 4],
    elapsed: f32,
    script_elapsed: f64,
    script_error: f64,
    duration: f32,
    easing: Easing,
    value: [f32; 4],
}

impl TweenSlot {
    const EMPTY: Self = Self {
        active: false,
        dirty: false,
        script_owned: false,
        id: StableId(0),
        property: TweenProperty::Position,
        from: [0.0; 4],
        to: [0.0; 4],
        elapsed: 0.0,
        script_elapsed: 0.0,
        script_error: 0.0,
        duration: 1.0,
        easing: Easing::Linear,
        value: [0.0; 4],
    };
}

/// Array-backed tween pool.
#[derive(Clone, Debug)]
pub struct TweenPool {
    slots: [TweenSlot; MAX_TWEENS],
    len: usize,
    dropped: u32,
}

impl Default for TweenPool {
    fn default() -> Self {
        Self::new()
    }
}

impl TweenPool {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            slots: [TweenSlot::EMPTY; MAX_TWEENS],
            len: 0,
            dropped: 0,
        }
    }

    /// Stop every tween.
    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            slot.active = false;
            slot.dirty = false;
            slot.script_owned = false;
        }
        self.len = 0;
    }

    /// Number of running tweens.
    pub fn active(&self) -> usize {
        self.len
    }

    /// Start a tween. Returns `None` when the pool is full.
    #[allow(clippy::too_many_arguments)]
    pub fn tween(
        &mut self,
        id: StableId,
        property: TweenProperty,
        from: [f32; 4],
        to: [f32; 4],
        seconds: f32,
        easing: Easing,
    ) -> Option<u16> {
        if !seconds.is_finite() || seconds < 0. || !from.iter().chain(&to).all(|v| v.is_finite()) {
            self.dropped = self.dropped.saturating_add(1);
            return None;
        }
        // Native tweens can still reuse a completed native slot immediately,
        // but a pending script endpoint belongs to its owner until applied.
        let Some(index) = self
            .slots
            .iter()
            .position(|s| !(s.active || (s.script_owned && s.dirty)))
        else {
            self.dropped = self.dropped.saturating_add(1);
            return None;
        };
        let slot = &mut self.slots[index];
        *slot = TweenSlot {
            active: true,
            dirty: true,
            script_owned: false,
            id,
            property,
            from,
            to,
            duration: seconds.max(f32::EPSILON),
            easing,
            value: from,
            ..TweenSlot::EMPTY
        };
        self.len += 1;
        Some(index as u16)
    }

    /// Advance every tween. Returns how many finished this step.
    pub fn update(&mut self, dt: f32) -> usize {
        let mut finished = 0;
        for slot in &mut self.slots {
            if !slot.active {
                continue;
            }
            let complete = if slot.script_owned {
                slot.advance_script(dt.max(0.0))
            } else {
                slot.elapsed += dt.max(0.0);
                let t = (slot.elapsed / slot.duration).clamp(0.0, 1.0);
                let eased = slot.easing.apply(t);
                for axis in 0..4 {
                    slot.value[axis] = slot.from[axis] + (slot.to[axis] - slot.from[axis]) * eased;
                }
                t >= 1.0
            };
            slot.dirty = true;
            if complete {
                slot.active = false;
                self.len -= 1;
                finished += 1;
            }
        }
        finished
    }

    /// Dropped tweens.
    pub fn dropped_tweens(&self) -> u32 {
        self.dropped
    }
    pub(crate) fn cancel_entity(&mut self, entity: StableId) {
        for slot in &mut self.slots {
            if slot.id == entity {
                if slot.active {
                    self.len -= 1;
                }
                slot.active = false;
                slot.dirty = false;
                slot.script_owned = false;
            }
        }
    }

    /// Copy every changed value into `out` and apply transform tweens to the
    /// world. Returns the number of writes.
    pub fn apply_into(&mut self, world: &mut MpWorld, out: &mut [TweenWrite]) -> usize {
        let mut written = 0;
        for slot in &mut self.slots {
            if !slot.dirty {
                continue;
            }
            if written < out.len() {
                out[written] = TweenWrite {
                    id: slot.id,
                    property: slot.property,
                    value: slot.value,
                };
                written += 1;
            }
            match slot.property {
                // Colour and alpha drive components, not the transform; keeping
                // the two paths in separate calls means neither holds a world
                // borrow while the other mutates the same entity.
                TweenProperty::Color | TweenProperty::Alpha => apply_visual(slot, world),
                _ => apply_transform(slot, world),
            }
            slot.dirty = false;
            if !slot.active {
                slot.script_owned = false;
            }
        }
        written
    }
}

pub(crate) fn apply_write(write: TweenWrite, world: &mut MpWorld) {
    let slot = TweenSlot {
        id: write.id,
        property: write.property,
        value: write.value,
        ..TweenSlot::EMPTY
    };
    match write.property {
        TweenProperty::Color | TweenProperty::Alpha => apply_visual(&slot, world),
        _ => apply_transform(&slot, world),
    }
}

fn apply_transform(slot: &TweenSlot, world: &mut MpWorld) {
    let Some(entity) = world.entity(slot.id) else {
        return;
    };
    let Ok(mut transform) = world.world_mut().get::<&mut Transform>(entity) else {
        return;
    };
    match slot.property {
        TweenProperty::Position => {
            transform.x = slot.value[0];
            transform.y = slot.value[1];
        }
        TweenProperty::Scale => {
            transform.scale_x = slot.value[0];
            transform.scale_y = slot.value[1];
        }
        TweenProperty::Rotation => transform.rot = slot.value[0],
        TweenProperty::Color | TweenProperty::Alpha => {}
    }
}

/// Write a colour/alpha tween into every visual component on the entity.
///
/// `Color` replaces RGBA with the tween's four channels; `Alpha` drives only
/// the alpha channel from `value[0]` (the scalar slot, like `Rotation`), so a
/// fade never clobbers an authored tint. `ShapeSdf` updates both its fill and
/// its border, because a border-only shape draws through `border`.
fn apply_visual(slot: &TweenSlot, world: &mut MpWorld) {
    let Some(entity) = world.entity(slot.id) else {
        return;
    };
    let world = world.world_mut();
    let write = |color: &mut [f32; 4]| match slot.property {
        TweenProperty::Alpha => color[3] = slot.value[0].clamp(0.0, 1.0),
        _ => *color = slot.value,
    };
    if let Ok(mut shape) = world.get::<&mut ShapeSdf>(entity) {
        write(&mut shape.fill);
        write(&mut shape.border);
    }
    if let Ok(mut sprite) = world.get::<&mut SpriteRenderer>(entity) {
        write(&mut sprite.color);
    }
    if let Ok(mut nine) = world.get::<&mut NineSlice>(entity) {
        write(&mut nine.color);
    }
    if let Ok(mut text) = world.get::<&mut mp_schema::TextMsdf>(entity) {
        write(&mut text.color);
    }
}

#[cfg(test)]
mod tests;
