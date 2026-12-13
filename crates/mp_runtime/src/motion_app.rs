//! App-owned motion, stepped after declarative effects.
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
    pub fn tweens_mut(&mut self) -> &mut TweenPool {
        &mut self.motion.tweens
    }
    pub fn timelines_mut(&mut self) -> &mut TimelinePool {
        &mut self.motion.timelines
    }
    pub fn completed_timeline_tags(&self) -> &[u32] {
        self.motion.timelines.completed_tags()
    }
    pub fn dropped_tweens(&self) -> u32 {
        self.motion
            .tweens
            .dropped_tweens()
            .saturating_add(self.fx.dropped_tweens())
    }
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
