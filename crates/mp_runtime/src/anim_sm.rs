//! Bounded animation states, transitions and frame markers.
use crate::flipbook::FlipbookClipId;
use crate::motion::MotionError;
mod playback;
mod pool;
pub use playback::AnimEvent;
pub use pool::{AnimHandle, AnimSmPool};
/// Maximum anim states constant.
pub const MAX_ANIM_STATES: usize = 8;
/// Maximum anim transitions constant.
pub const MAX_ANIM_TRANSITIONS: usize = 16;
/// Maximum frame markers constant.
pub const MAX_FRAME_MARKERS: usize = 8;
/// Maximum anim events constant.
pub const MAX_ANIM_EVENTS: usize = 128;
#[derive(Clone, Copy, Debug)]
/// Frame marker.
pub struct FrameMarker {
    /// Frame.
    pub frame: u16,
    /// Tag.
    pub tag: u32,
}
#[derive(Clone, Copy, Debug)]
/// Anim state.
pub struct AnimState {
    /// Clip.
    pub clip: FlipbookClipId,
    /// Speed.
    pub speed: f32,
    /// On complete.
    pub on_complete: Option<u8>,
    pub(crate) markers: [Option<FrameMarker>; MAX_FRAME_MARKERS],
    error: Option<MotionError>,
}
impl AnimState {
    /// Create a new instance.
    pub fn new(clip: FlipbookClipId) -> Self {
        Self {
            clip,
            speed: 1.,
            on_complete: None,
            markers: [None; MAX_FRAME_MARKERS],
            error: None,
        }
    }
    /// Marker.
    pub fn marker(mut self, frame: u16, tag: u32) -> Self {
        if self.markers.iter().flatten().any(|m| m.frame == frame) {
            self.error = Some(MotionError::InvalidValue);
        } else if let Some(slot) = self.markers.iter_mut().find(|m| m.is_none()) {
            *slot = Some(FrameMarker { frame, tag });
        } else {
            self.error = Some(MotionError::Capacity);
        }
        self
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Transition {
    pub from: u8,
    pub trigger: u32,
    pub to: u8,
}
#[derive(Clone, Copy, Debug)]
/// Anim state machine.
pub struct AnimStateMachine {
    pub(crate) states: [Option<AnimState>; MAX_ANIM_STATES],
    pub(crate) transitions: [Option<Transition>; MAX_ANIM_TRANSITIONS],
    pub(crate) error: Option<MotionError>,
}
impl Default for AnimStateMachine {
    fn default() -> Self {
        Self::new()
    }
}
impl AnimStateMachine {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            states: [None; MAX_ANIM_STATES],
            transitions: [None; MAX_ANIM_TRANSITIONS],
            error: None,
        }
    }
    /// State.
    pub fn state(mut self, id: u8, state: AnimState) -> Self {
        if let Some(error) = state.error {
            self.error.get_or_insert(error);
        }
        match self.states.get_mut(usize::from(id)) {
            Some(slot) if slot.is_none() => *slot = Some(state),
            _ => {
                self.error.get_or_insert(MotionError::InvalidState);
            }
        }
        self
    }
    /// Transition.
    pub fn transition(mut self, from: u8, trigger: u32, to: u8) -> Self {
        if self
            .transitions
            .iter()
            .flatten()
            .any(|t| t.from == from && t.trigger == trigger)
        {
            self.error.get_or_insert(MotionError::InvalidState);
        } else if let Some(slot) = self.transitions.iter_mut().find(|s| s.is_none()) {
            *slot = Some(Transition { from, trigger, to });
        } else {
            self.error.get_or_insert(MotionError::Capacity);
        }
        self
    }
    pub(crate) fn get(&self, id: u8) -> Result<AnimState, MotionError> {
        self.states
            .get(usize::from(id))
            .copied()
            .flatten()
            .ok_or(MotionError::InvalidState)
    }
}
