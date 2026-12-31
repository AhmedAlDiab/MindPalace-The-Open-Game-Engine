//! App-owned motion, stepped after declarative effects.
use mp_schema::{ShapeSdf, SpriteRenderer, Transform};

use crate::motion::MotionClock;
use crate::timeline::TimelinePool;
use crate::tween::{MAX_TWEENS, TweenPool, TweenProperty, TweenWrite};
use crate::{GameApp, StableId};
pub(crate) struct MotionState {
    clock: MotionClock,
    tweens: TweenPool,
    pub(crate) timelines: TimelinePool,
    pub(crate) animations: crate::anim_sm::AnimSmPool,
    writes: [TweenWrite; MAX_TWEENS],
}
impl Default for MotionState {
    fn default() -> Self {
        Self {
            clock: MotionClock::default(),
            tweens: TweenPool::new(),
            timelines: TimelinePool::new(),
            animations: crate::anim_sm::AnimSmPool::new(),
            writes: [TweenWrite {
                id: StableId(0),
                property: TweenProperty::Position,
                value: [0.; 4],
            }; MAX_TWEENS],
        }
    }
}
impl GameApp {
    /// Select a frame in the sprite's active atlas without loading assets. Only
    /// a name longer than the existing string capacity needs a cold allocation.
    pub fn set_sprite_frame(&mut self, id: StableId, frame: &str) -> bool {
        let Some(entity) = self.entity(id) else {
            return false;
        };
        let Ok(mut sprite) = self.world.world().get::<&mut SpriteRenderer>(entity) else {
            return false;
        };
        if frame.trim().is_empty() || self.require_active_frame(&sprite.atlas, frame).is_none() {
            return false;
        }
        sprite.frame.clear();
        sprite.frame.push_str(frame);
        true
    }

    /// Set sRGB colour on each supported visual, including border-only shapes.
    /// As with colour tweens this replaces RGBA, not just the alpha channel.
    pub fn set_tint(&mut self, id: StableId, rgba: [f32; 4]) -> bool {
        if !rgba.iter().all(|v| (0.0..=1.0).contains(v)) {
            return false;
        }
        let Some(entity) = self.entity(id) else {
            return false;
        };
        let world = self.world.world_mut();
        let mut changed = false;
        if let Ok(mut sprite) = world.get::<&mut SpriteRenderer>(entity) {
            sprite.color = rgba;
            changed = true;
        }
        if let Ok(mut shape) = world.get::<&mut ShapeSdf>(entity) {
            shape.fill = rgba;
            shape.border = rgba;
            changed = true;
        }
        changed
    }

    /// Set the border color and stroke width on an entity's [`ShapeSdf`] component.
    pub fn set_shape_border(&mut self, id: StableId, rgba: [f32; 4], width: f32) -> bool {
        if !rgba.iter().all(|v| (0.0..=1.0).contains(v)) || !width.is_finite() || width < 0.0 {
            return false;
        }
        let Some(entity) = self.entity(id) else {
            return false;
        };
        let Ok(mut shape) = self.world.world_mut().get::<&mut ShapeSdf>(entity) else {
            return false;
        };
        shape.border = rgba;
        shape.border_width = width;
        true
    }

    /// Set the corner radius on an entity's [`ShapeSdf`] component.
    pub fn set_shape_corner_radius(&mut self, id: StableId, radius: f32) -> bool {
        if !radius.is_finite() || radius < 0.0 {
            return false;
        }
        let Some(entity) = self.entity(id) else {
            return false;
        };
        let Ok(mut shape) = self.world.world_mut().get::<&mut ShapeSdf>(entity) else {
            return false;
        };
        shape.corner_radius = radius;
        true
    }

    /// Set the alpha channel on an entity's [`SpriteRenderer`] and/or [`ShapeSdf`].
    pub fn set_alpha(&mut self, id: StableId, alpha: f32) -> bool {
        if !(0.0..=1.0).contains(&alpha) {
            return false;
        }
        let Some(entity) = self.entity(id) else {
            return false;
        };
        let world = self.world.world_mut();
        let mut changed = false;
        if let Ok(mut sprite) = world.get::<&mut SpriteRenderer>(entity) {
            sprite.color[3] = alpha;
            changed = true;
        }
        if let Ok(mut shape) = world.get::<&mut ShapeSdf>(entity) {
            shape.fill[3] = alpha;
            shape.border[3] = alpha;
            changed = true;
        }
        changed
    }

    /// Return the axis-aligned world bounds `[x, y, w, h]` of an entity, if present.
    pub fn entity_bounds(&self, id: StableId) -> Option<[f32; 4]> {
        let entity = self.entity(id)?;
        let ecs = self.world().world();
        let tr = ecs.get::<&Transform>(entity).ok()?;
        let sx = tr.scale_x.abs();
        let sy = tr.scale_y.abs();
        let (w, h) = if let Ok(shape) = ecs.get::<&ShapeSdf>(entity) {
            (shape.size[0].abs() * sx, shape.size[1].abs() * sy)
        } else if let Ok(sprite) = ecs.get::<&SpriteRenderer>(entity) {
            let (bw, bh) = self
                .atlas_frame_size(&sprite.atlas, &sprite.frame)
                .map_or((32.0, 32.0), |[w, h]| (w, h));
            (bw.abs() * sx, bh.abs() * sy)
        } else {
            return None;
        };
        Some([tr.x - w * 0.5, tr.y - h * 0.5, w, h])
    }

    /// Start or retarget the script position tween from the current transform.
    /// Zero seconds finishes on the next positive motion step, even below epsilon.
    pub fn tween_script_position(&mut self, id: StableId, x: f32, y: f32, seconds: f32) -> bool {
        let Some(entity) = self.entity(id) else {
            return false;
        };
        let Ok(tr) = self.world.world().get::<&Transform>(entity) else {
            return false;
        };
        self.motion
            .tweens
            .replace_script_position(id, [tr.x, tr.y], [x, y], seconds)
    }

    /// Cancel only this live transform's script tween, without jumping to its end.
    pub fn stop_script_tween(&mut self, id: StableId) -> bool {
        let Some(entity) = self.entity(id) else {
            return false;
        };
        self.world.world().get::<&Transform>(entity).is_ok()
            && self.motion.tweens.stop_script_position(id)
    }

    /// Tweens mut.
    pub fn tweens_mut(&mut self) -> &mut TweenPool {
        &mut self.motion.tweens
    }
    /// Timelines mut.
    pub fn timelines_mut(&mut self) -> &mut TimelinePool {
        &mut self.motion.timelines
    }
    /// Completed timeline tags.
    pub fn completed_timeline_tags(&self) -> &[u32] {
        self.motion.timelines.completed_tags()
    }
    /// Dropped tweens.
    pub fn dropped_tweens(&self) -> u32 {
        self.motion
            .tweens
            .dropped_tweens()
            .saturating_add(self.fx.dropped_tweens())
    }
    /// Dropped timelines.
    pub fn dropped_timelines(&self) -> u32 {
        self.motion.timelines.dropped_timelines()
    }
    pub(crate) fn step_motion(&mut self, dt: f32) {
        let units = self.motion.clock.advance(dt);
        if dt > 0. {
            self.motion.tweens.update(dt);
            self.motion
                .tweens
                .apply_into(&mut self.world, &mut self.motion.writes);
        }
        self.motion.timelines.step(units, &mut self.world);
        self.motion.animations.step(units, self.fx.flipbooks_mut());
    }
    pub(crate) fn clear_motion(&mut self) {
        self.motion.clock = MotionClock::default();
        self.motion.tweens.clear();
        self.motion.timelines.clear();
        self.motion.animations.clear(self.fx.flipbooks_mut());
    }
    pub(crate) fn cancel_entity_motion(&mut self, entity: StableId) {
        self.motion.timelines.cancel_entity(entity);
        self.motion.tweens.cancel_entity(entity);
        self.motion
            .animations
            .cancel_entity(entity, self.fx.flipbooks_mut());
    }
}
