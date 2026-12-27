use super::*;
use crate::{StableId, flipbook::FlipbookPool};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Anim event.
pub struct AnimEvent {
    /// Entity.
    pub entity: StableId,
    /// State.
    pub state: u8,
    /// Frame.
    pub frame: u16,
    /// Tag.
    pub tag: Option<u32>,
}
impl AnimEvent {
    pub(super) const EMPTY: Self = Self {
        entity: StableId(0),
        state: 0,
        frame: 0,
        tag: None,
    };
}
fn emit(
    run: &pool::Run,
    events: &mut [AnimEvent; MAX_ANIM_EVENTS],
    len: &mut usize,
    dropped: &mut u32,
) {
    let state = run.machine.get(run.state).unwrap();
    let event = AnimEvent {
        entity: run.entity,
        state: run.state,
        frame: run.frame as u16,
        tag: state
            .markers
            .iter()
            .flatten()
            .find(|m| usize::from(m.frame) == run.frame)
            .map(|m| m.tag),
    };
    if *len < MAX_ANIM_EVENTS {
        events[*len] = event;
        *len += 1;
    } else {
        *dropped = dropped.saturating_add(1);
    }
}
impl AnimSmPool {
    pub(crate) fn step(&mut self, units: u64, books: &mut FlipbookPool) {
        self.event_len = 0;
        self.reap_finished(books);
        if units == 0 {
            return;
        }
        for run in self.slots.iter_mut().flatten() {
            let mut remaining = units << 16; // shared Q16 tick clock -> Q32 ticks
            if !run.entered {
                emit(
                    run,
                    &mut self.events,
                    &mut self.event_len,
                    &mut self.dropped,
                );
                run.entered = true;
            }
            loop {
                let state = run.machine.get(run.state).unwrap();
                books.show(run.render, state.clip, run.frame);
                if run.finished || state.speed == 0. {
                    break;
                }
                let clip = books.clip(state.clip).unwrap();
                // Ceil prevents exceeding 256 frame boundaries in a 4x tick.
                let period = ((60. * (1u64 << 32) as f64)
                    / (f64::from(clip.fps) * f64::from(state.speed)))
                .ceil()
                .min(u64::MAX as f64) as u64;
                let needed = period - run.elapsed;
                if remaining < needed {
                    run.elapsed += remaining;
                    break;
                }
                remaining -= needed;
                run.elapsed = 0;
                if run.frame + 1 < clip.frames.len() {
                    run.frame += 1;
                } else if clip.looping {
                    run.frame = 0;
                } else if let Some(next) = state.on_complete {
                    run.state = next;
                    run.frame = 0;
                } else {
                    run.finished = true;
                    break;
                }
                emit(
                    run,
                    &mut self.events,
                    &mut self.event_len,
                    &mut self.dropped,
                );
            }
        }
    }
}
