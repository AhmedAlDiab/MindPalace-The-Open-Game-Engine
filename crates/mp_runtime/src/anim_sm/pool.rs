use super::*;
use crate::{StableId, flipbook::FlipbookPool};
pub const MAX_ANIM_MACHINES: usize = 32;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Anim handle.
pub struct AnimHandle {
    scene: u64,
    slot: u8,
    generation: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clear_releases_render_slots_and_rejects_stale_or_out_of_range_handles() {
        let mut books = FlipbookPool::default();
        let clip = books
            .register_clip(crate::flipbook::FlipbookClip {
                atlas: "test".into(),
                frames: vec!["a".into()],
                fps: 60.,
                looping: true,
                z_layer: 0.,
            })
            .unwrap();
        let machine = AnimStateMachine::new().state(0, AnimState::new(clip));
        let mut pool = AnimSmPool::new();
        let stale = pool.start(StableId(1), machine, 0, &mut books).unwrap();
        assert_eq!(books.active(), 1);
        pool.clear(&mut books);
        assert_eq!(books.active(), 0);
        assert_eq!(pool.active(), 0);
        pool.start(StableId(1), machine, 0, &mut books).unwrap();
        assert_eq!(pool.state(stale), Err(MotionError::InvalidHandle));
        assert_eq!(
            pool.state(AnimHandle {
                scene: 0,
                slot: u8::MAX,
                generation: 1
            }),
            Err(MotionError::InvalidHandle)
        );
    }

    #[test]
    fn terminal_animation_reaps_on_following_step() {
        let mut books = FlipbookPool::default();
        let clip = books
            .register_clip(crate::flipbook::FlipbookClip {
                atlas: "test".into(),
                frames: vec!["a".into(), "b".into()],
                fps: 60.,
                looping: false,
                z_layer: 0.,
            })
            .unwrap();
        let machine = AnimStateMachine::new().state(0, AnimState::new(clip));
        let mut pool = AnimSmPool::new();
        for i in 0..40 {
            let handle = pool.start(StableId(i), machine, 0, &mut books).unwrap();
            pool.step(1 << 16, &mut books);
            pool.step(1 << 16, &mut books);
            assert_eq!(pool.active(), 1);
            assert!(
                books.active() > 0,
                "final frame slot remains through completion step"
            );
            pool.step(1 << 16, &mut books);
            assert_eq!(pool.active(), 0);
            assert_eq!(books.active(), 0);
            assert_eq!(pool.state(handle), Err(MotionError::InvalidHandle));
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Run {
    pub machine: AnimStateMachine,
    pub entity: StableId,
    pub state: u8,
    pub render: usize,
    pub frame: usize,
    pub elapsed: u64,
    pub entered: bool,
    pub finished: bool,
}
/// Anim sm pool.
pub struct AnimSmPool {
    pub(super) slots: Box<[Option<Run>]>,
    pub(crate) scene: u64,
    generations: [u64; MAX_ANIM_MACHINES],
    pub(super) events: [AnimEvent; MAX_ANIM_EVENTS],
    pub(super) event_len: usize,
    pub(super) dropped: u32,
}
impl Default for AnimSmPool {
    fn default() -> Self {
        Self::new()
    }
}
impl AnimSmPool {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            // Allocate once; moving GameApp must not copy all machine slots.
            slots: vec![None; MAX_ANIM_MACHINES].into_boxed_slice(),
            scene: 0,
            generations: [0; MAX_ANIM_MACHINES],
            events: [AnimEvent::EMPTY; MAX_ANIM_EVENTS],
            event_len: 0,
            dropped: 0,
        }
    }
    pub(crate) fn start(
        &mut self,
        entity: StableId,
        machine: AnimStateMachine,
        initial: u8,
        books: &mut FlipbookPool,
    ) -> Result<AnimHandle, MotionError> {
        if let Some(error) = machine.error {
            return Err(error);
        }
        let first = machine.get(initial)?;
        for state in machine.states.iter().flatten() {
            let clip = books.clip(state.clip).ok_or(MotionError::InvalidClip)?;
            let rate = f64::from(clip.fps) * f64::from(state.speed);
            if !state.speed.is_finite() || state.speed < 0. || rate > 3840. {
                return Err(MotionError::InvalidValue);
            }
            if state
                .markers
                .iter()
                .flatten()
                .any(|m| usize::from(m.frame) >= clip.frames.len())
            {
                return Err(MotionError::InvalidValue);
            }
            if let Some(next) = state.on_complete {
                machine.get(next)?;
            }
        }
        for transition in machine.transitions.iter().flatten() {
            machine.get(transition.from)?;
            machine.get(transition.to)?;
        }
        let slot = self
            .slots
            .iter()
            .position(Option::is_none)
            .ok_or(MotionError::Capacity)?;
        let generation = self.generations[slot]
            .checked_add(1)
            .ok_or(MotionError::Overflow)?;
        let render = books.reserve(entity, first.clip)?;
        self.generations[slot] = generation;
        self.slots[slot] = Some(Run {
            machine,
            entity,
            state: initial,
            render,
            frame: 0,
            elapsed: 0,
            entered: false,
            finished: false,
        });
        Ok(AnimHandle {
            scene: self.scene,
            slot: slot as u8,
            generation,
        })
    }
    fn run_mut(&mut self, handle: AnimHandle) -> Result<&mut Run, MotionError> {
        let slot = usize::from(handle.slot);
        if self.scene != handle.scene || self.generations.get(slot) != Some(&handle.generation) {
            return Err(MotionError::InvalidHandle);
        }
        self.slots
            .get_mut(slot)
            .and_then(Option::as_mut)
            .ok_or(MotionError::InvalidHandle)
    }
    /// Set state.
    pub fn set_state(&mut self, handle: AnimHandle, state: u8) -> Result<(), MotionError> {
        let run = self.run_mut(handle)?;
        run.machine.get(state)?;
        run.state = state;
        run.frame = 0;
        run.elapsed = 0;
        run.entered = false;
        run.finished = false;
        Ok(())
    }
    /// Trigger.
    pub fn trigger(&mut self, handle: AnimHandle, trigger: u32) -> Result<(), MotionError> {
        let run = self.run_mut(handle)?;
        let next = run
            .machine
            .transitions
            .iter()
            .flatten()
            .find(|t| t.from == run.state && t.trigger == trigger)
            .map(|t| t.to)
            .ok_or(MotionError::InvalidState)?;
        self.set_state(handle, next)
    }
    /// State.
    pub fn state(&mut self, handle: AnimHandle) -> Result<u8, MotionError> {
        Ok(self.run_mut(handle)?.state)
    }
    /// Active.
    pub fn active(&self) -> usize {
        self.slots.iter().flatten().count()
    }
    /// Events.
    pub fn events(&self) -> &[AnimEvent] {
        &self.events[..self.event_len]
    }
    /// Dropped anim events.
    pub fn dropped_anim_events(&self) -> u32 {
        self.dropped
    }
    pub(crate) fn stop(&mut self, handle: AnimHandle, books: &mut FlipbookPool) -> bool {
        if self.run_mut(handle).is_err() {
            return false;
        }
        let run = self.slots[usize::from(handle.slot)].take().unwrap();
        books.release(run.render);
        true
    }
    pub(crate) fn cancel_entity(&mut self, entity: StableId, books: &mut FlipbookPool) {
        for slot in self.slots.iter_mut() {
            if slot.as_ref().is_some_and(|r| r.entity == entity) {
                books.release(slot.take().unwrap().render);
            }
        }
    }
    pub(crate) fn clear(&mut self, books: &mut FlipbookPool) {
        for slot in self.slots.iter_mut() {
            if let Some(run) = slot.take() {
                books.release(run.render);
            }
        }
        self.event_len = 0;
    }

    pub(crate) fn reap_finished(&mut self, books: &mut FlipbookPool) {
        for slot in &mut self.slots {
            if let Some(run) = slot.as_ref()
                && run.finished
                && run
                    .machine
                    .get(run.state)
                    .is_ok_and(|s| s.on_complete.is_none())
                && !run
                    .machine
                    .transitions
                    .iter()
                    .flatten()
                    .any(|t| t.from == run.state)
            {
                books.release(run.render);
                *slot = None;
            }
        }
    }
}
