//! Minimal fixture plugin for graph indexing tests.

/// Placeholder plugin struct.
pub struct GamePlugin;

impl GamePlugin {
    /// Register a fixed-step system.
    pub fn build(&self) {
        add_fixed_system(step_game);
    }
}

fn add_fixed_system(_sys: fn()) {}

fn step_game() {}
