//! Deduplicated lifecycle state machine for `window.MPPortal`.

/// Deduplicated lifecycle hook emitted to `window.MPPortal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortalLifecycleAction {
    /// Invoke `window.MPPortal.gameplayStart()`.
    GameplayStart,
    /// Invoke `window.MPPortal.gameplayStop()`.
    GameplayStop,
}

/// Deduplicates visibility/pause/resume transitions for `window.MPPortal`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortalLifecycleState {
    gameplay_active: bool,
}

impl PortalLifecycleState {
    /// Create a lifecycle tracker with gameplay initially inactive.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` when gameplay is currently marked active.
    pub fn is_gameplay_active(&self) -> bool {
        self.gameplay_active
    }

    /// Transition to visible/resumed, emitting `GameplayStart` only once.
    pub fn on_resume(&mut self) -> Option<PortalLifecycleAction> {
        if self.gameplay_active {
            return None;
        }
        self.gameplay_active = true;
        Some(PortalLifecycleAction::GameplayStart)
    }

    /// Transition to hidden/paused, emitting `GameplayStop` only once.
    pub fn on_pause(&mut self) -> Option<PortalLifecycleAction> {
        if !self.gameplay_active {
            return None;
        }
        self.gameplay_active = false;
        Some(PortalLifecycleAction::GameplayStop)
    }
}
