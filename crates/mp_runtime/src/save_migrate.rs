//! Declarative forward-only migration tables for [`VersionedSave`](crate::save::VersionedSave).
//!
//! Tables are `const`-constructible (`0` heap allocations to build). Fast-path
//! loads where `found == target` skip `serde_json::Value` completely.

use std::fmt;

use serde_json::Value;

/// Maximum migration hops allowed for any table or chain resolution.
pub const MAX_MIGRATION_HOPS: usize = 32;

/// Pure deterministic JSON transform from one save version to the next.
pub type MigrationFn = fn(Value) -> Result<Value, String>;

/// One strictly forward migration step (`from < to`).
#[derive(Clone, Copy, Debug)]
pub struct MigrationStep {
    pub from: u32,
    pub to: u32,
    pub apply: MigrationFn,
}

/// Errors produced while validating or executing a [`MigrationTable`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MigrationError {
    /// A step does not strictly advance the version (`to <= from`).
    InvalidStep { from: u32, to: u32 },
    /// More than one step starts from the same source version.
    DuplicateFrom(u32),
    /// The table or resolved chain exceeds [`MAX_MIGRATION_HOPS`].
    TooManyHops { max: usize },
    /// No valid forward path connects `from` to `target`.
    NoPath { from: u32, target: u32 },
    /// A step's transform function returned an error.
    TransformFailed { from: u32, to: u32, reason: String },
}

impl fmt::Display for MigrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidStep { from, to } => {
                write!(
                    f,
                    "invalid migration step {from} -> {to}: target must exceed source"
                )
            }
            Self::DuplicateFrom(from) => {
                write!(f, "duplicate migration step starting at version {from}")
            }
            Self::TooManyHops { max } => {
                write!(f, "migration exceeds maximum of {max} hops")
            }
            Self::NoPath { from, target } => {
                write!(f, "no migration path from version {from} to {target}")
            }
            Self::TransformFailed { from, to, reason } => {
                write!(f, "migration {from} -> {to} failed: {reason}")
            }
        }
    }
}

impl std::error::Error for MigrationError {}

/// Ordered declarative table of forward-only save migrations.
#[derive(Clone, Copy, Debug)]
pub struct MigrationTable<'a> {
    steps: &'a [MigrationStep],
}

impl<'a> MigrationTable<'a> {
    /// Construct a table from a static or borrowed slice (`0` allocations).
    pub const fn new(steps: &'a [MigrationStep]) -> Self {
        Self { steps }
    }

    pub const fn steps(&self) -> &'a [MigrationStep] {
        self.steps
    }

    /// Reject non-forward/cycle steps, duplicate sources, and tables over [`MAX_MIGRATION_HOPS`].
    pub fn validate(&self) -> Result<(), MigrationError> {
        if self.steps.len() > MAX_MIGRATION_HOPS {
            return Err(MigrationError::TooManyHops {
                max: MAX_MIGRATION_HOPS,
            });
        }
        for (i, step) in self.steps.iter().enumerate() {
            if step.to <= step.from {
                return Err(MigrationError::InvalidStep {
                    from: step.from,
                    to: step.to,
                });
            }
            for other in &self.steps[..i] {
                if other.from == step.from {
                    return Err(MigrationError::DuplicateFrom(step.from));
                }
            }
        }
        Ok(())
    }

    fn find_step(&self, from: u32) -> Option<&'a MigrationStep> {
        self.steps.iter().find(|step| step.from == from)
    }

    /// Verify every version in `min_version..=target` reaches `target` without gaps or overshoots.
    pub fn validate_chain(&self, min_version: u32, target: u32) -> Result<(), MigrationError> {
        self.validate()?;
        if min_version > target {
            return Err(MigrationError::NoPath {
                from: min_version,
                target,
            });
        }
        for start in min_version..target {
            let mut current = start;
            let mut hops = 0usize;
            while current < target {
                if hops >= MAX_MIGRATION_HOPS {
                    return Err(MigrationError::TooManyHops {
                        max: MAX_MIGRATION_HOPS,
                    });
                }
                let Some(step) = self.find_step(current) else {
                    return Err(MigrationError::NoPath {
                        from: current,
                        target,
                    });
                };
                if step.to > target {
                    return Err(MigrationError::NoPath {
                        from: step.from,
                        target,
                    });
                }
                current = step.to;
                hops += 1;
            }
        }
        Ok(())
    }

    /// Apply forward migration steps deterministically from `found` until `target`.
    pub fn migrate_value(
        &self,
        found: u32,
        target: u32,
        mut data: Value,
    ) -> Result<Value, MigrationError> {
        self.validate()?;
        if found == target {
            return Ok(data);
        }
        if found > target {
            return Err(MigrationError::NoPath {
                from: found,
                target,
            });
        }
        let mut current = found;
        let mut hops = 0usize;
        while current < target {
            if hops >= MAX_MIGRATION_HOPS {
                return Err(MigrationError::TooManyHops {
                    max: MAX_MIGRATION_HOPS,
                });
            }
            let Some(step) = self.find_step(current) else {
                return Err(MigrationError::NoPath {
                    from: current,
                    target,
                });
            };
            if step.to > target {
                return Err(MigrationError::NoPath {
                    from: step.from,
                    target,
                });
            }
            data = (step.apply)(data).map_err(|reason| MigrationError::TransformFailed {
                from: step.from,
                to: step.to,
                reason,
            })?;
            current = step.to;
            hops += 1;
        }
        Ok(data)
    }
}
