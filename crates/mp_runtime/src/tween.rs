//! Fixed-capacity tweens for `StableId` entities.
//!
//! Every slot lives in one array, so starting, stepping and applying a tween
//! never allocates. Values are written to the caller's slice and, for the
//! transform properties, straight into the ECS.

use mp_core::Easing;
use mp_ecs::MpWorld;
use mp_schema::{NineSlice, ShapeSdf, SpriteRenderer, Transform};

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
    dropped: u32,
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
            dropped: 0,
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
        if !seconds.is_finite() || seconds < 0. || !from.iter().chain(&to).all(|v| v.is_finite()) {
            self.dropped = self.dropped.saturating_add(1);
            return None;
        }
        let Some(index) = self.slots.iter().position(|slot| !slot.active) else {
            self.dropped = self.dropped.saturating_add(1);
            return None;
        };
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
            }
        }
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
            match slot.property {
                // Colour and alpha drive components, not the transform; keeping
                // the two paths in separate calls means neither holds a world
                // borrow while the other mutates the same entity.
                TweenProperty::Color | TweenProperty::Alpha => apply_visual(slot, world),
                _ => apply_transform(slot, world),
            }
            slot.dirty = false;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(pool: &mut TweenPool, prop: TweenProperty, to: [f32; 4], easing: Easing) -> u16 {
        pool.tween(StableId(1), prop, [0.0; 4], to, 1.0, easing)
            .unwrap()
    }

    #[test]
    fn invalid_tween_values_do_not_consume_capacity() {
        let mut pool = TweenPool::new();
        for (a, b, t) in [
            (f32::NAN, 1., 1.),
            (0., f32::INFINITY, 1.),
            (0., 1., -1.),
            (0., 1., f32::NAN),
        ] {
            assert!(
                pool.tween(
                    StableId(1),
                    TweenProperty::Alpha,
                    [a; 4],
                    [b; 4],
                    t,
                    Easing::Linear
                )
                .is_none()
            );
        }
        assert_eq!(pool.dropped_tweens(), 4);
        assert_eq!(pool.active(), 0);
        assert!(
            pool.tween(
                StableId(1),
                TweenProperty::Alpha,
                [0.; 4],
                [1.; 4],
                0.,
                Easing::Linear
            )
            .is_some()
        );
        assert_eq!(pool.update(0.1), 1);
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

    fn visual_world() -> (MpWorld, mp_ecs::Entity, StableId) {
        let mut world = MpWorld::new();
        let id = StableId(9);
        let entity = world.spawn_with_id(id).unwrap();
        world
            .world_mut()
            .insert_one(entity, Transform::default())
            .unwrap();
        world
            .world_mut()
            .insert_one(
                entity,
                ShapeSdf {
                    z_layer: 0.0,
                    shape: mp_schema::ShapeKind::RoundedRect,
                    size: [32.0, 32.0],
                    corner_radius: 0.0,
                    fill: [1.0, 1.0, 1.0, 1.0],
                    border: [1.0, 0.0, 0.0, 1.0],
                    border_width: 2.0,
                    shadow_feather: 0.0,
                    shadow_offset: [0.0, 0.0],
                    shadow_strength: 0.0,
                    clip_rect: None,
                },
            )
            .unwrap();
        world
            .world_mut()
            .insert_one(
                entity,
                SpriteRenderer {
                    atlas: "a.atlas.json".into(),
                    frame: "f".into(),
                    color: [1.0, 1.0, 1.0, 1.0],
                    z_layer: 0.0,
                },
            )
            .unwrap();
        world
            .world_mut()
            .insert_one(
                entity,
                NineSlice {
                    atlas: "a.atlas.json".into(),
                    frame: "f".into(),
                    border: [2.0; 4],
                    color: [1.0, 1.0, 1.0, 1.0],
                    z_layer: 0.0,
                },
            )
            .unwrap();
        (world, entity, id)
    }

    fn empty_writes() -> [TweenWrite; MAX_TWEENS] {
        [TweenWrite {
            id: StableId(0),
            property: TweenProperty::Color,
            value: [0.0; 4],
        }; MAX_TWEENS]
    }

    fn assert_color(actual: [f32; 4], expected: [f32; 4]) {
        for axis in 0..4 {
            assert!(
                (actual[axis] - expected[axis]).abs() < 1e-5,
                "channel {axis}: {actual:?} != {expected:?}"
            );
        }
    }

    #[test]
    fn color_tween_writes_shape_sprite_and_nine_slice() {
        let (mut world, _entity, id) = visual_world();
        let mut pool = TweenPool::new();
        pool.tween(
            id,
            TweenProperty::Color,
            [1.0; 4],
            [0.2, 0.4, 0.6, 0.8],
            1.0,
            Easing::Linear,
        )
        .unwrap();
        pool.update(1.0);
        let mut out = empty_writes();
        assert_eq!(pool.apply_into(&mut world, &mut out), 1);

        let entity_ref = world.entity(id).unwrap();
        let shape = world.world().get::<&ShapeSdf>(entity_ref).unwrap();
        assert_color(shape.fill, [0.2, 0.4, 0.6, 0.8]);
        assert_color(shape.border, [0.2, 0.4, 0.6, 0.8]);
        assert_color(
            world
                .world()
                .get::<&SpriteRenderer>(entity_ref)
                .unwrap()
                .color,
            [0.2, 0.4, 0.6, 0.8],
        );
        assert_color(
            world.world().get::<&NineSlice>(entity_ref).unwrap().color,
            [0.2, 0.4, 0.6, 0.8],
        );
        // The transform is untouched by a colour tween.
        assert_eq!(world.world().get::<&Transform>(entity_ref).unwrap().x, 0.0);
    }

    #[test]
    fn alpha_tween_only_changes_the_alpha_channel() {
        let (mut world, _entity, id) = visual_world();
        let mut pool = TweenPool::new();
        pool.tween(
            id,
            TweenProperty::Alpha,
            [1.0, 0.0, 0.0, 0.0],
            [0.25, 0.0, 0.0, 0.0],
            1.0,
            Easing::Linear,
        )
        .unwrap();
        pool.update(1.0);
        let mut out = empty_writes();
        pool.apply_into(&mut world, &mut out);

        let entity_ref = world.entity(id).unwrap();
        let shape = world.world().get::<&ShapeSdf>(entity_ref).unwrap();
        assert_color(shape.fill, [1.0, 1.0, 1.0, 0.25]);
        assert_color(shape.border, [1.0, 0.0, 0.0, 0.25]);
        assert_color(
            world
                .world()
                .get::<&SpriteRenderer>(entity_ref)
                .unwrap()
                .color,
            [1.0, 1.0, 1.0, 0.25],
        );
        assert_color(
            world.world().get::<&NineSlice>(entity_ref).unwrap().color,
            [1.0, 1.0, 1.0, 0.25],
        );
    }
}
