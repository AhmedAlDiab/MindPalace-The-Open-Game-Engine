//! Level solvability specifications and evaluation types for `mp verify-levels`.

use serde::{Deserialize, Serialize};

/// Metadata describing one level exposed by [`crate::GamePlugin::levels`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelSpec {
    /// Identifier.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Par.
    pub par: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Maximum moves.
    pub max_moves: Option<u32>,
}

impl LevelSpec {
    /// Create a new instance.
    pub fn new(id: impl Into<String>, par: Option<u32>) -> Self {
        Self {
            id: id.into(),
            par,
            max_moves: None,
        }
    }

    /// Return a copy configured with maximum moves.
    pub fn with_max_moves(mut self, max_moves: u32) -> Self {
        self.max_moves = Some(max_moves);
        self
    }
}

/// Result returned by [`crate::GamePlugin::solve_level`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LevelSolveOutcome {
    /// Level solved within the given move count.
    Solved {
        /// Moves.
        moves: u32,
    },
    /// Level has no valid solution.
    Unsolvable {
        /// Reason.
        reason: String,
    },
}

/// Compact failure entry emitted only for unsolvable or out-of-par levels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelFailure {
    /// Level.
    pub level: String,
    /// Reason.
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Par.
    pub par: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Moves.
    pub moves: Option<u32>,
}

/// Evaluate one solver outcome against `spec`, returning `None` when passing.
pub fn evaluate_level(spec: &LevelSpec, outcome: LevelSolveOutcome) -> Option<LevelFailure> {
    match outcome {
        LevelSolveOutcome::Unsolvable { reason } => Some(LevelFailure {
            level: spec.id.clone(),
            reason,
            par: spec.par,
            moves: None,
        }),
        LevelSolveOutcome::Solved { moves } => {
            if let Some(max) = spec.max_moves.or(spec.par)
                && moves > max
            {
                return Some(LevelFailure {
                    level: spec.id.clone(),
                    reason: format!("out of par ({moves} > {max})"),
                    par: spec.par,
                    moves: Some(moves),
                });
            }
            None
        }
    }
}
