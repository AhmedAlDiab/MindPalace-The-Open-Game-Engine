//! Tick-driven scene transitions.
//!
//! A transition runs `Out` and then `In`. It reports `Swapped` exactly once,
//! at the end of `Out`, so the caller changes scene at that moment.

use mp_core::Easing;

/// Transition style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransitionKind {
    #[default]
    /// Fade variant.
    Fade,
    /// Slide left variant.
    SlideLeft,
    /// Slide right variant.
    SlideRight,
    /// Slide up variant.
    SlideUp,
    /// Slide down variant.
    SlideDown,
}

/// Current phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransitionState {
    #[default]
    /// Idle variant.
    Idle,
    /// Out variant.
    Out,
    /// In variant.
    In,
}

/// What happened during one step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransitionEvent {
    #[default]
    /// None variant.
    None,
    /// `Out` finished; swap the scene now.
    Swapped,
    /// Both phases finished.
    Finished,
}

/// Fade and slide state machine.
#[derive(Clone, Copy, Debug)]
pub struct SceneTransition {
    kind: TransitionKind,
    out_seconds: f32,
    in_seconds: f32,
    state: TransitionState,
    elapsed: f32,
    progress: f32,
}

impl Default for SceneTransition {
    fn default() -> Self {
        Self::new(TransitionKind::Fade, 0.25, 0.25)
    }
}

impl SceneTransition {
    /// Create a new instance.
    pub fn new(kind: TransitionKind, out_seconds: f32, in_seconds: f32) -> Self {
        Self {
            kind,
            out_seconds: out_seconds.max(f32::EPSILON),
            in_seconds: in_seconds.max(f32::EPSILON),
            state: TransitionState::Idle,
            elapsed: 0.0,
            progress: 0.0,
        }
    }

    /// Start (or restart) the transition.
    pub fn begin(&mut self) {
        self.state = TransitionState::Out;
        self.elapsed = 0.0;
        self.progress = 0.0;
    }

    /// Start in the `In` phase, already fully covered (`progress = 1.0`).
    ///
    /// A declarative scene-load transition fades the freshly loaded scene *in*:
    /// there is no previous scene to fade out, and the caller never receives
    /// [`TransitionEvent::Swapped`].
    pub fn begin_enter(&mut self) {
        self.state = TransitionState::In;
        self.elapsed = 0.0;
        self.progress = 1.0;
    }

    /// State.
    pub fn state(&self) -> TransitionState {
        self.state
    }

    /// Kind.
    pub fn kind(&self) -> TransitionKind {
        self.kind
    }

    /// Advance one fixed step.
    pub fn update(&mut self, dt: f32) -> TransitionEvent {
        match self.state {
            TransitionState::Idle => TransitionEvent::None,
            TransitionState::Out => {
                self.elapsed += dt.max(0.0);
                self.progress = (self.elapsed / self.out_seconds).clamp(0.0, 1.0);
                if self.progress >= 1.0 {
                    self.state = TransitionState::In;
                    self.elapsed = 0.0;
                    return TransitionEvent::Swapped;
                }
                TransitionEvent::None
            }
            TransitionState::In => {
                self.elapsed += dt.max(0.0);
                self.progress = 1.0 - (self.elapsed / self.in_seconds).clamp(0.0, 1.0);
                if self.progress <= 0.0 {
                    self.state = TransitionState::Idle;
                    self.elapsed = 0.0;
                    return TransitionEvent::Finished;
                }
                TransitionEvent::None
            }
        }
    }

    /// Opacity of the covering layer: `0.0` clear, `1.0` fully covered.
    pub fn alpha(&self) -> f32 {
        match self.state {
            TransitionState::Idle => 0.0,
            TransitionState::Out => Easing::EaseInOutQuad.apply(self.progress),
            TransitionState::In => Easing::EaseInOutQuad.apply(self.progress),
        }
    }

    /// Canvas-space offset of the incoming content.
    pub fn offset(&self, canvas: [f32; 2], amount: f32) -> [f32; 2] {
        let distance = match self.kind {
            TransitionKind::Fade => 0.0,
            _ => amount * (1.0 - self.alpha()),
        };
        let offset = match self.kind {
            TransitionKind::Fade => [0.0, 0.0],
            TransitionKind::SlideLeft => [-distance, 0.0],
            TransitionKind::SlideRight => [distance, 0.0],
            TransitionKind::SlideUp => [0.0, -distance],
            TransitionKind::SlideDown => [0.0, distance],
        };
        [
            offset[0].clamp(-canvas[0].abs(), canvas[0].abs()),
            offset[1].clamp(-canvas[1].abs(), canvas[1].abs()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_transitions_do_nothing() {
        let mut transition = SceneTransition::default();
        assert_eq!(transition.update(0.1), TransitionEvent::None);
        assert_eq!(transition.alpha(), 0.0);
    }

    #[test]
    fn out_swaps_once_then_finishes() {
        let mut transition = SceneTransition::new(TransitionKind::Fade, 0.2, 0.2);
        transition.begin();
        let mut events = Vec::new();
        for _ in 0..4 {
            events.push(transition.update(0.1));
        }
        assert_eq!(
            events
                .iter()
                .filter(|event| **event == TransitionEvent::Swapped)
                .count(),
            1
        );
        assert_eq!(events.last(), Some(&TransitionEvent::Finished));
        assert_eq!(transition.state(), TransitionState::Idle);
    }

    #[test]
    fn alpha_peaks_at_the_swap() {
        let mut transition = SceneTransition::new(TransitionKind::Fade, 0.4, 0.4);
        transition.begin();
        transition.update(0.2);
        let mid = transition.alpha();
        assert!(mid > 0.0 && mid < 1.0);
        transition.update(0.2);
        assert_eq!(transition.alpha(), 1.0);
    }

    #[test]
    fn slides_use_the_matching_axis() {
        let mut transition = SceneTransition::new(TransitionKind::SlideLeft, 1.0, 1.0);
        transition.begin();
        transition.update(0.5);
        let offset = transition.offset([1080.0, 2400.0], 200.0);
        assert!(offset[0] < 0.0);
        assert_eq!(offset[1], 0.0);
    }

    #[test]
    fn begin_enter_fades_in_without_swapping() {
        let mut transition = SceneTransition::new(TransitionKind::Fade, 0.2, 0.4);
        transition.begin_enter();
        assert_eq!(transition.state(), TransitionState::In);
        assert_eq!(transition.alpha(), 1.0, "a load starts fully covered");
        let mut events = Vec::new();
        for _ in 0..4 {
            events.push(transition.update(0.1));
        }
        assert!(
            !events.contains(&TransitionEvent::Swapped),
            "a load has no outgoing scene to swap away from"
        );
        assert_eq!(events.last(), Some(&TransitionEvent::Finished));
        assert_eq!(transition.state(), TransitionState::Idle);
        assert_eq!(transition.alpha(), 0.0);
    }
}
