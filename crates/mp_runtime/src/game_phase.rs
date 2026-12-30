//! Built-in zero-allocation [`GamePhase`] lifecycle state machine.

use serde::{Deserialize, Serialize};

/// High-level game lifecycle phase tracked on [`crate::GameApp`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GamePhase {
    /// Title or initial start screen.
    #[default]
    Start,
    /// Active gameplay loop.
    Play,
    /// Simulation paused.
    Paused,
    /// Current stage/level cleared.
    LevelClear,
    /// Full game victory screen.
    Win,
    /// Game over / defeat screen.
    Over,
}

/// Zero-allocation phase tracker preserving previous phase and tick count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GamePhaseState {
    /// Current active phase.
    pub current: GamePhase,
    /// Phase active prior to the most recent transition.
    pub previous: GamePhase,
    /// Number of [`crate::GameApp::step`] calls elapsed in `current`.
    pub ticks_in_phase: u64,
    /// Total number of phase transitions recorded.
    pub transitions: u32,
}

impl GamePhaseState {
    /// Create a new state machine starting in [`GamePhase::Start`].
    pub const fn new() -> Self {
        Self {
            current: GamePhase::Start,
            previous: GamePhase::Start,
            ticks_in_phase: 0,
            transitions: 0,
        }
    }

    /// Transition to `next`. Returns `false` if already in `next`.
    pub fn set(&mut self, next: GamePhase) -> bool {
        if self.current == next {
            return false;
        }
        self.previous = self.current;
        self.current = next;
        self.ticks_in_phase = 0;
        self.transitions = self.transitions.saturating_add(1);
        true
    }

    /// Advance the elapsed tick counter for the current phase.
    pub fn tick(&mut self) {
        self.ticks_in_phase = self.ticks_in_phase.saturating_add(1);
    }

    /// Return `true` when the active phase is [`GamePhase::Play`].
    pub const fn is_playing(&self) -> bool {
        matches!(self.current, GamePhase::Play)
    }
}

#[cfg(test)]
#[path = "game_phase_tests.rs"]
mod tests;
