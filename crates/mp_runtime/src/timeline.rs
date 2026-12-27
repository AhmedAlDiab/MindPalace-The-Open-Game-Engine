//! Fixed-capacity choreography. Builders retain errors until atomic pool start.
//! Completion tags clear at the next motion phase, including paused ticks.
use crate::motion::{MotionError, duration};
use crate::tween::TweenProperty;
use mp_core::{Easing, StableId};
mod pool;
pub use pool::{TimelineHandle, TimelinePool};
/// Maximum timelines constant.
pub const MAX_TIMELINES: usize = 32;
/// Maximum timeline steps constant.
pub const MAX_TIMELINE_STEPS: usize = 16;
#[derive(Clone, Copy, Debug)]
/// Tween spec.
pub struct TweenSpec {
    pub(crate) entity: StableId,
    pub(crate) property: TweenProperty,
    pub(crate) from: [f32; 4],
    pub(crate) to: [f32; 4],
    pub(crate) duration: u64,
    pub(crate) easing: Easing,
}
impl TweenSpec {
    /// Create a new instance.
    pub fn new(
        entity: StableId,
        property: TweenProperty,
        from: [f32; 4],
        to: [f32; 4],
        seconds: f32,
        easing: Easing,
    ) -> Result<Self, MotionError> {
        if !from.iter().chain(to.iter()).all(|v| v.is_finite()) {
            return Err(MotionError::InvalidValue);
        }
        Ok(Self {
            entity,
            property,
            from,
            to,
            duration: duration(seconds)?,
            easing,
        })
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scheduled {
    pub spec: TweenSpec,
    pub start: u64,
}
#[derive(Clone, Copy, Debug)]
/// Tween timeline.
pub struct TweenTimeline {
    pub(crate) tag: u32,
    pub(crate) steps: [Option<Scheduled>; MAX_TIMELINE_STEPS],
    pub(crate) len: usize,
    pub(crate) end: u64,
    group_start: Option<u64>,
    pub(crate) error: Option<MotionError>,
}
impl TweenTimeline {
    /// Create a new instance.
    pub fn new(tag: u32) -> Self {
        Self {
            tag,
            steps: [None; MAX_TIMELINE_STEPS],
            len: 0,
            end: 0,
            group_start: None,
            error: None,
        }
    }
    /// Then.
    pub fn then(mut self, tween: TweenSpec) -> Self {
        let start = self.end;
        self.group_start = Some(start);
        self.push(tween, start);
        self
    }
    /// With.
    pub fn with(mut self, tween: TweenSpec) -> Self {
        if let Some(start) = self.group_start {
            self.push(tween, start);
        } else {
            self.error.get_or_insert(MotionError::InvalidValue);
        }
        self
    }
    fn push(&mut self, spec: TweenSpec, start: u64) {
        if self.error.is_some() {
            return;
        }
        if self.len == MAX_TIMELINE_STEPS {
            self.error = Some(MotionError::Capacity);
            return;
        }
        let Some(end) = start.checked_add(spec.duration) else {
            self.error = Some(MotionError::Overflow);
            return;
        };
        self.steps[self.len] = Some(Scheduled { spec, start });
        self.len += 1;
        self.end = self.end.max(end);
    }
    /// Delay.
    pub fn delay(mut self, seconds: f32) -> Self {
        match duration(seconds).and_then(|d| self.end.checked_add(d).ok_or(MotionError::Overflow)) {
            Ok(end) => {
                self.end = end;
                self.group_start = None;
            }
            Err(error) => {
                self.error.get_or_insert(error);
            }
        }
        self
    }
    /// Shift the entire schedule by `index * step_seconds` for per-entity spawn loops.
    /// Call after building each timeline; this does not space its individual steps.
    pub fn stagger(mut self, index: u32, step_seconds: f32) -> Self {
        let offset = duration(step_seconds)
            .and_then(|d| d.checked_mul(u64::from(index)).ok_or(MotionError::Overflow));
        match offset.and_then(|o| {
            self.end
                .checked_add(o)
                .map(|end| (o, end))
                .ok_or(MotionError::Overflow)
        }) {
            Ok((offset, end)) => {
                for step in self.steps.iter_mut().flatten() {
                    step.start += offset;
                }
                self.group_start = self.group_start.map(|v| v + offset);
                self.end = end;
            }
            Err(error) => {
                self.error.get_or_insert(error);
            }
        }
        self
    }
}
