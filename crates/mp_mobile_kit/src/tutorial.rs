//! Persisted `Spotlight` tutorial sequencer coordinated with [`AdPacingPolicy`].

use mp_runtime::MemoryStorage;
use mp_runtime::save::{SaveError, VersionedSave};
use mp_runtime::ui::Spotlight;
use mp_ui::UIRect;
use serde::{Deserialize, Serialize};

use crate::ad_pacing::AdPacingPolicy;

/// Tutorial save version constant.
pub const TUTORIAL_SAVE_VERSION: u32 = 1;

/// One spotlight tutorial step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TutorialStep {
    /// Identifier.
    pub id: u16,
    /// Target.
    pub target: UIRect,
}

/// Serializable tutorial progress stored in `VersionedSave<TutorialState>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TutorialState {
    /// Step index.
    pub step_index: u16,
    /// Whether completed is enabled.
    pub completed: bool,
}

/// Fixed-capacity tutorial step machine (zero heap allocations in hot loop).
#[derive(Clone, Copy, Debug)]
pub struct TutorialSequencer<const N: usize> {
    steps: [Option<TutorialStep>; N],
    len: usize,
    state: TutorialState,
}

impl<const N: usize> Default for TutorialSequencer<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> TutorialSequencer<N> {
    /// Create a new instance.
    pub const fn new() -> Self {
        Self {
            steps: [None; N],
            len: 0,
            state: TutorialState {
                step_index: 0,
                completed: false,
            },
        }
    }

    /// Append a step. Returns `false` when at capacity `N`.
    pub fn push_step(&mut self, step: TutorialStep) -> bool {
        if self.len >= N || self.len >= usize::from(u16::MAX) {
            return false;
        }
        self.steps[self.len] = Some(step);
        self.len += 1;
        true
    }

    /// Active.
    pub fn active(&self) -> bool {
        !self.state.completed && (self.state.step_index as usize) < self.len
    }

    /// Completed.
    pub fn completed(&self) -> bool {
        self.state.completed || self.len == 0
    }

    /// State.
    pub fn state(&self) -> TutorialState {
        self.state
    }

    /// Restore.
    pub fn restore(&mut self, state: TutorialState) {
        self.state = state;
        if self.len > 0 && (self.state.step_index as usize) >= self.len {
            self.state.completed = true;
        }
    }

    /// Current step.
    pub fn current_step(&self) -> Option<TutorialStep> {
        if !self.active() {
            return None;
        }
        self.steps[self.state.step_index as usize]
    }

    /// Advance to the next step; returns `true` when the tutorial completes.
    pub fn advance(&mut self) -> bool {
        if self.state.completed {
            return true;
        }
        let next = (self.state.step_index as usize).saturating_add(1);
        if next >= self.len {
            self.state.step_index = self.len as u16;
            self.state.completed = true;
            true
        } else {
            self.state.step_index = next as u16;
            false
        }
    }

    /// Skip.
    pub fn skip(&mut self) {
        self.state.step_index = self.len as u16;
        self.state.completed = true;
    }

    /// Update a runtime [`Spotlight`] to highlight the active step (or clear it).
    pub fn sync_spotlight(&self, spotlight: &mut Spotlight) {
        match self.current_step() {
            Some(step) => spotlight.set(step.target),
            None => spotlight.clear(),
        }
    }

    /// Inform [`AdPacingPolicy`] whether tutorial ad deferral should be active.
    pub fn sync_ad_pacing(&self, pacing: &mut AdPacingPolicy) {
        pacing.set_tutorial_active(self.active());
    }

    /// Save.
    pub fn save(&self, storage: &mut MemoryStorage, key: &str) -> Result<(), SaveError> {
        let bytes = VersionedSave::new(TUTORIAL_SAVE_VERSION, self.state).to_bytes()?;
        storage.set(key, &bytes)?;
        Ok(())
    }

    /// Load.
    pub fn load(&mut self, storage: &MemoryStorage, key: &str) -> Result<bool, SaveError> {
        let Some(bytes) = storage.get(key) else {
            return Ok(false);
        };
        let state =
            VersionedSave::<TutorialState>::from_bytes_expecting(bytes, TUTORIAL_SAVE_VERSION)?;
        self.restore(state);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ad_pacing::AdPacingConfig;

    #[test]
    fn sequences_spotlight_defers_ads_and_persists_progress() {
        let mut seq: TutorialSequencer<4> = TutorialSequencer::new();
        assert!(seq.push_step(TutorialStep {
            id: 1,
            target: UIRect {
                x: 10.0,
                y: 20.0,
                width: 100.0,
                height: 50.0
            },
        }));
        assert!(seq.push_step(TutorialStep {
            id: 2,
            target: UIRect {
                x: 30.0,
                y: 80.0,
                width: 100.0,
                height: 50.0
            },
        }));
        let mut spot = Spotlight::new();
        let mut pacing = AdPacingPolicy::new(AdPacingConfig::default());
        seq.sync_spotlight(&mut spot);
        seq.sync_ad_pacing(&mut pacing);
        assert!(spot.active());
        pacing.tick(70.0);
        assert!(!pacing.should_request_banner());

        assert!(!seq.advance());
        let mut store = MemoryStorage::new();
        seq.save(&mut store, "tut").unwrap();

        let mut reloaded: TutorialSequencer<4> = TutorialSequencer::new();
        reloaded.steps = seq.steps;
        reloaded.len = seq.len;
        assert!(reloaded.load(&store, "tut").unwrap());
        assert_eq!(reloaded.current_step().unwrap().id, 2);
        assert!(reloaded.advance());
        reloaded.sync_spotlight(&mut spot);
        reloaded.sync_ad_pacing(&mut pacing);
        assert!(!spot.active());
        assert!(pacing.should_request_banner());
    }

    #[test]
    fn restore_before_push_step_does_not_mark_tutorial_complete() {
        let mut seq: TutorialSequencer<4> = TutorialSequencer::new();
        seq.restore(TutorialState {
            step_index: 1,
            completed: false,
        });
        assert_eq!(seq.state().step_index, 1);
        assert!(!seq.state().completed);

        let rect = UIRect {
            x: 0.0,
            y: 0.0,
            width: 50.0,
            height: 50.0,
        };
        assert!(seq.push_step(TutorialStep {
            id: 10,
            target: rect
        }));
        assert!(seq.push_step(TutorialStep {
            id: 20,
            target: rect
        }));
        assert!(seq.active());
        assert!(!seq.completed());
        assert_eq!(seq.current_step().unwrap().id, 20);

        seq.restore(TutorialState {
            step_index: 2,
            completed: false,
        });
        assert!(seq.completed());
        assert!(!seq.active());
    }
}
