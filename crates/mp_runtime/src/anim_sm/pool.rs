use super::*;
use crate::{StableId, flipbook::FlipbookPool};
pub const MAX_ANIM_MACHINES: usize = 32;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimHandle {
    pub(crate) slot: u8,
    pub(crate) generation: u64,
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
pub struct AnimSmPool {
    pub(super) slots: Box<[Option<Run>]>,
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
    pub fn new() -> Self {
        Self {
            // Allocate once; moving GameApp must not copy all machine slots.
            slots: vec![None; MAX_ANIM_MACHINES].into_boxed_slice(),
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
            slot: slot as u8,
            generation,
        })
    }
    fn run_mut(&mut self, handle: AnimHandle) -> Result<&mut Run, MotionError> {
        let slot = usize::from(handle.slot);
        if self.generations[slot] != handle.generation {
            return Err(MotionError::InvalidHandle);
        }
        self.slots[slot].as_mut().ok_or(MotionError::InvalidHandle)
    }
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
    pub fn state(&mut self, handle: AnimHandle) -> Result<u8, MotionError> {
        Ok(self.run_mut(handle)?.state)
    }
    pub fn active(&self) -> usize {
        self.slots.iter().flatten().count()
    }
    pub fn events(&self) -> &[AnimEvent] {
        &self.events[..self.event_len]
    }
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
    pub(crate) fn clear(&mut self) {
        self.slots.fill(None);
        self.event_len = 0;
    }
}
