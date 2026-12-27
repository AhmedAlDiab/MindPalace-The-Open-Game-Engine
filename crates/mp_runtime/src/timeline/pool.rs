use super::*;
use crate::tween::{TweenWrite, apply_write};
use mp_ecs::MpWorld;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Timeline handle.
pub struct TimelineHandle {
    scene: u64,
    slot: u8,
    generation: u64,
}
#[derive(Clone, Copy)]
struct Run {
    timeline: TweenTimeline,
    elapsed: u64,
    done: [bool; MAX_TIMELINE_STEPS],
}
/// Timeline pool.
pub struct TimelinePool {
    slots: Box<[Option<Run>]>,
    pub(crate) scene: u64,
    generations: [u64; MAX_TIMELINES],
    completed: [u32; MAX_TIMELINES],
    completed_len: usize,
    dropped: u32,
}
impl Default for TimelinePool {
    fn default() -> Self {
        Self::new()
    }
}
impl TimelinePool {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            // Allocate once without constructing a large array on the host stack.
            slots: vec![None; MAX_TIMELINES].into_boxed_slice(),
            scene: 0,
            generations: [0; MAX_TIMELINES],
            completed: [0; MAX_TIMELINES],
            completed_len: 0,
            dropped: 0,
        }
    }
    /// Start.
    pub fn start(&mut self, timeline: TweenTimeline) -> Result<TimelineHandle, MotionError> {
        if let Some(error) = timeline.error {
            if error == MotionError::Capacity {
                self.dropped = self.dropped.saturating_add(1);
            }
            return Err(error);
        }
        let Some(slot) = self.slots.iter().position(Option::is_none) else {
            self.dropped = self.dropped.saturating_add(1);
            return Err(MotionError::Capacity);
        };
        let Some(generation) = self.generations[slot].checked_add(1) else {
            self.dropped = self.dropped.saturating_add(1);
            return Err(MotionError::Overflow);
        };
        self.generations[slot] = generation;
        self.slots[slot] = Some(Run {
            timeline,
            elapsed: 0,
            done: [false; MAX_TIMELINE_STEPS],
        });
        Ok(TimelineHandle {
            scene: self.scene,
            slot: slot as u8,
            generation: self.generations[slot],
        })
    }
    /// Cancel.
    pub fn cancel(&mut self, handle: TimelineHandle) -> bool {
        let slot = usize::from(handle.slot);
        if self.scene != handle.scene || self.generations.get(slot) != Some(&handle.generation) {
            return false;
        }
        self.slots.get_mut(slot).and_then(Option::take).is_some()
    }
    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.slots.fill(None);
        self.completed_len = 0;
    }
    /// Active.
    pub fn active(&self) -> usize {
        self.slots.iter().flatten().count()
    }
    /// Dropped timelines.
    pub fn dropped_timelines(&self) -> u32 {
        self.dropped
    }
    /// Completed tags.
    pub fn completed_tags(&self) -> &[u32] {
        &self.completed[..self.completed_len]
    }
    pub(crate) fn cancel_entity(&mut self, entity: StableId) {
        for slot in self.slots.iter_mut() {
            if slot.as_ref().is_some_and(|r| {
                r.timeline
                    .steps
                    .iter()
                    .flatten()
                    .any(|s| s.spec.entity == entity)
            }) {
                *slot = None;
            }
        }
    }
    pub(crate) fn step(&mut self, units: u64, world: &mut MpWorld) {
        self.completed_len = 0;
        if units == 0 {
            return;
        }
        let mut completions = [(u64::MAX, usize::MAX, 0); MAX_TIMELINES];
        let mut count = 0;
        for (slot_index, slot) in self.slots.iter_mut().enumerate() {
            let Some(run) = slot else {
                continue;
            };
            let old = run.elapsed;
            let next = old.saturating_add(units).min(run.timeline.end);
            // Endpoints write at their completion time; active steps write at
            // next. Sort by time, then declaration order for deterministic ties.
            let mut writes = [None; MAX_TIMELINE_STEPS];
            let mut write_count = 0;
            for (i, step) in run.timeline.steps.iter().flatten().enumerate() {
                if run.done[i]
                    || step.start > next
                    || (step.spec.duration > 0 && next == step.start)
                {
                    continue;
                }
                let end = step.start + step.spec.duration;
                let time = next.min(end);
                let fraction = if step.spec.duration == 0 {
                    1.
                } else {
                    (time.saturating_sub(step.start) as f64 / step.spec.duration as f64) as f32
                };
                let eased = step.spec.easing.apply(fraction);
                let value = if fraction >= 1. {
                    step.spec.to
                } else {
                    std::array::from_fn(|axis| {
                        (f64::from(step.spec.from[axis])
                            + (f64::from(step.spec.to[axis]) - f64::from(step.spec.from[axis]))
                                * f64::from(eased)) as f32
                    })
                };
                writes[write_count] = Some((
                    time,
                    i,
                    TweenWrite {
                        id: step.spec.entity,
                        property: step.spec.property,
                        value,
                    },
                ));
                write_count += 1;
                run.done[i] = next >= end;
            }
            writes[..write_count]
                .sort_unstable_by_key(|w| w.as_ref().map(|&(time, i, _)| (time, i)));
            for (_, _, write) in writes.into_iter().flatten() {
                apply_write(write, world);
            }
            run.elapsed = next;
            if next == run.timeline.end {
                completions[count] = (
                    run.timeline.end.saturating_sub(old),
                    slot_index,
                    run.timeline.tag,
                );
                count += 1;
                *slot = None;
            }
        }
        completions[..count].sort_unstable_by_key(|&(time, slot, _)| (time, slot));
        for &(_, _, tag) in &completions[..count] {
            self.completed[self.completed_len] = tag;
            self.completed_len += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeline_cancel_rejects_out_of_bounds_slot() {
        assert!(!TimelinePool::new().cancel(TimelineHandle {
            scene: 0,
            slot: u8::MAX,
            generation: 0
        }));
    }
    #[test]
    fn generation_overflow_counts_as_dropped_without_starting() {
        let mut pool = TimelinePool::new();
        pool.generations[0] = u64::MAX;
        assert_eq!(
            pool.start(TweenTimeline::new(1)),
            Err(MotionError::Overflow)
        );
        assert_eq!(pool.active(), 0);
        assert_eq!(pool.dropped_timelines(), 1);
    }
}
