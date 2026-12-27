//! Atomic animation start and app-owned event lifetime.
use crate::anim_sm::{AnimEvent, AnimHandle, AnimSmPool, AnimStateMachine};
use crate::flipbook::FlipbookPool;
use crate::motion::MotionError;
use crate::{GameApp, StableId};
impl GameApp {
    /// Flipbooks mut.
    pub fn flipbooks_mut(&mut self) -> &mut FlipbookPool {
        self.fx.flipbooks_mut()
    }
    /// Start animation.
    pub fn start_animation(
        &mut self,
        entity: StableId,
        machine: AnimStateMachine,
        initial: u8,
    ) -> Result<AnimHandle, MotionError> {
        if self.entity(entity).is_none() {
            return Err(MotionError::InvalidValue);
        }
        self.motion
            .animations
            .start(entity, machine, initial, self.fx.flipbooks_mut())
    }
    /// Anim sms mut.
    pub fn anim_sms_mut(&mut self) -> &mut AnimSmPool {
        &mut self.motion.animations
    }
    /// Stop animation.
    pub fn stop_animation(&mut self, handle: AnimHandle) -> bool {
        self.motion.animations.stop(handle, self.fx.flipbooks_mut())
    }
    /// Anim events.
    pub fn anim_events(&self) -> &[AnimEvent] {
        self.motion.animations.events()
    }
    /// Dropped anim events.
    pub fn dropped_anim_events(&self) -> u32 {
        self.motion.animations.dropped_anim_events()
    }
}
