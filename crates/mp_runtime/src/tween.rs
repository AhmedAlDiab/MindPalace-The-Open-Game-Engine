//! Fixed-capacity tweens for `StableId` entities.
//!
//! Every slot lives in one array, so starting, stepping and applying a tween
//! never allocates. Values are written to the caller's slice and, for the
//! transform properties, straight into the ECS.

use mp_core::Easing;
use mp_ecs::MpWorld;
use mp_schema::Transform;

use crate::StableId;

/// Maximum tweens alive at once.
pub const MAX_TWEENS: usize = 256;

/// Which component field a tween drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TweenProperty {
    Position,
    Scale,
    Rotation,
    Color,
    Alpha,
}

/// One value produced by [`TweenPool::apply_into`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenWrite {
    pub id: StableId,
    pub property: TweenProperty,
    pub value: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
struct TweenSlot {
    active: bool,
    dirty: bool,
    id: StableId,
    property: TweenProperty,
    from: [f32; 4],
    to: [f32; 4],
    elapsed: f32,
    duration: f32,
    easing: Easing,
    value: [f32; 4],
}

impl TweenSlot {
    const EMPTY: Self = Self {
        active: false,
        dirty: false,
        id: StableId(0),
        property: TweenProperty::Position,
        from: [0.0; 4],
        to: [0.0; 4],
        elapsed: 0.0,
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
}

impl Default for TweenPool {
    fn default() -> Self {
        Self::new()
    }
}

impl TweenPool {
    pub fn new() -> Self {
        Self {
            slots: [TweenSlot::EMPTY; MAX_TWEENS],
            len: 0,
        }
    }

    /// Stop every tween.
    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            slot.active = false;
            slot.dirty = false;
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
        let index = self.slots.iter().position(|slot| !slot.active)?;
        let slot = &mut self.slots[index];
        *slot = TweenSlot {
            active: true,
            dirty: true,
            id,
            property,
            from,
            to,
            elapsed: 0.0,
            duration: seconds.max(f32::EPSILON),
            easing,
            value: from,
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
            slot.elapsed += dt.max(0.0);
            let t = (slot.elapsed / slot.duration).clamp(0.0, 1.0);
            let eased = slot.easing.apply(t);
            for axis in 0..4 {
                slot.value[axis] = slot.from[axis] + (slot.to[axis] - slot.from[axis]) * eased;
            }
            slot.dirty = true;
            if t >= 1.0 {
                slot.active = false;
                self.len -= 1;
                finished += 1;
            }
        }
        finished
    }

    /// Copy every changed value into `out` and apply transform tweens to the
    /// world. Returns the number of writes.
    pub fn apply_into(&mut self, world: &mut MpWorld, out: &mut [TweenWrite; MAX_TWEENS]) -> usize {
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
            apply_transform(slot, world);
            slot.dirty = false;
        }
        written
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

#[cfg(test)]
mod tests {
    use super::*;

    fn add(pool: &mut TweenPool, prop: TweenProperty, to: [f32; 4], easing: Easing) -> u16 {
        pool.tween(StableId(1), prop, [0.0; 4], to, 1.0, easing)
            .unwrap()
    }

    #[test]
    fn values_are_clamped_to_the_endpoints() {
        let mut pool = TweenPool::new();
        add(&mut pool, TweenProperty::Alpha, [1.0; 4], Easing::Linear);
        pool.update(0.5);
        assert_eq!(pool.slots[0].value[0], 0.5);
        pool.update(1.0);
        assert_eq!(pool.slots[0].value[0], 1.0);
        assert_eq!(pool.active(), 0);
    }

    #[test]
    fn every_easing_curve_is_available() {
        for easing in [
            Easing::Linear,
            Easing::EaseInQuad,
            Easing::EaseOutQuad,
            Easing::EaseInOutQuad,
            Easing::EaseOutCubic,
            Easing::EaseOutBack,
        ] {
            let mut pool = TweenPool::new();
            add(&mut pool, TweenProperty::Position, [10.0; 4], easing);
            pool.update(1.0);
            assert_eq!(pool.slots[0].value[0], 10.0, "{easing:?}");
        }
    }

    #[test]
    fn full_pool_returns_none_and_clear_resets() {
        let mut pool = TweenPool::new();
        for _ in 0..MAX_TWEENS {
            add(&mut pool, TweenProperty::Scale, [1.0; 4], Easing::Linear);
        }
        assert_eq!(pool.active(), MAX_TWEENS);
        assert!(
            pool.tween(
                StableId(1),
                TweenProperty::Scale,
                [0.0; 4],
                [1.0; 4],
                1.0,
                Easing::Linear
            )
            .is_none()
        );
        pool.clear();
        assert_eq!(pool.active(), 0);
    }

    #[test]
    fn apply_into_reports_writes_and_moves_transforms() {
        let mut world = MpWorld::new();
        let id = StableId(7);
        let entity = world.spawn_with_id(id).unwrap();
        world
            .world_mut()
            .insert_one(entity, Transform::default())
            .unwrap();
        let mut pool = TweenPool::new();
        pool.tween(
            id,
            TweenProperty::Position,
            [0.0; 4],
            [100.0; 4],
            1.0,
            Easing::Linear,
        )
        .unwrap();
        pool.update(0.5);
        let mut out = [TweenWrite {
            id: StableId(0),
            property: TweenProperty::Color,
            value: [0.0; 4],
        }; MAX_TWEENS];
        assert_eq!(pool.apply_into(&mut world, &mut out), 1);
        let transform = world.world_mut().get::<&Transform>(entity).unwrap();
        assert_eq!((transform.x, transform.y), (50.0, 50.0));
    }
}
