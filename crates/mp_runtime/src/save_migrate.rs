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
    /// From.
    pub from: u32,
    /// To.
    pub to: u32,
    /// Apply.
    pub apply: MigrationFn,
}

/// Errors produced while validating or executing a [`MigrationTable`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MigrationError {
    /// A step does not strictly advance the version (`to <= from`).
    InvalidStep {
        /// From.
        from: u32,
        /// To.
        to: u32,
    },
    /// More than one step starts from the same source version.
    DuplicateFrom(u32),
    /// The table or resolved chain exceeds [`MAX_MIGRATION_HOPS`].
    TooManyHops {
        /// Maximum.
        max: usize,
    },
    /// No valid forward path connects `from` to `target`.
    NoPath {
        /// From.
        from: u32,
        /// Target.
        target: u32,
    },
    /// The save slot was written by a newer version than this build supports.
    NewerThanBuild {
        /// Found.
        found: u32,
        /// Target.
        target: u32,
        /// Known versions.
        known_versions: Vec<u32>,
    },
    /// The save slot's version is not present anywhere in the migration table.
    UnknownVersion {
        /// Found.
        found: u32,
        /// Target.
        target: u32,
        /// Known versions.
        known_versions: Vec<u32>,
    },
    /// A forward migration step needed to bridge `from` to `target` is missing.
    MissingStep {
        /// From.
        from: u32,
        /// Target.
        target: u32,
        /// Known versions.
        known_versions: Vec<u32>,
    },
    /// A step's transform function returned an error.
    TransformFailed {
        /// From.
        from: u32,
        /// To.
        to: u32,
        /// Reason.
        reason: String,
    },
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
            Self::NewerThanBuild {
                found,
                target,
                known_versions,
            } => {
                write!(
                    f,
                    "save version {found} is newer than build target {target} (known versions: {known_versions:?})"
                )
            }
            Self::UnknownVersion {
                found,
                target,
                known_versions,
            } => {
                write!(
                    f,
                    "unknown save version {found} for target {target} (known versions: {known_versions:?})"
                )
            }
            Self::MissingStep {
                from,
                target,
                known_versions,
            } => {
                write!(
                    f,
                    "missing migration step from version {from} toward target {target} (known versions: {known_versions:?})"
                )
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

    /// Steps.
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

    /// Sorted, deduplicated list of every version referenced by this table.
    pub fn known_versions(&self) -> Vec<u32> {
        let mut versions = Vec::with_capacity(self.steps.len() * 2);
        for step in self.steps {
            versions.push(step.from);
            versions.push(step.to);
        }
        versions.sort_unstable();
        versions.dedup();
        versions
    }

    /// Resolve the exact forward `(from, to)` migration chain without mutating data.
    pub fn plan_chain(&self, found: u32, target: u32) -> Result<Vec<(u32, u32)>, MigrationError> {
        self.validate()?;
        if found == target {
            return Ok(Vec::new());
        }
        let known = self.known_versions();
        if found > target {
            return Err(MigrationError::NewerThanBuild {
                found,
                target,
                known_versions: known,
            });
        }
        let mut chain = Vec::new();
        let mut current = found;
        let mut hops = 0usize;
        while current < target {
            if hops >= MAX_MIGRATION_HOPS {
                return Err(MigrationError::TooManyHops {
                    max: MAX_MIGRATION_HOPS,
                });
            }
            let Some(step) = self.find_step(current) else {
                if hops == 0 && !known.contains(&current) {
                    return Err(MigrationError::UnknownVersion {
                        found: current,
                        target,
                        known_versions: known,
                    });
                }
                return Err(MigrationError::MissingStep {
                    from: current,
                    target,
                    known_versions: known,
                });
            };
            if step.to > target {
                return Err(MigrationError::MissingStep {
                    from: step.from,
                    target,
                    known_versions: known,
                });
            }
            chain.push((step.from, step.to));
            current = step.to;
            hops += 1;
        }
        Ok(chain)
    }

    /// Apply forward migration steps deterministically from `found` until `target`.
    pub fn migrate_value(
        &self,
        found: u32,
        target: u32,
        mut data: Value,
    ) -> Result<Value, MigrationError> {
        let chain = self.plan_chain(found, target)?;
        for (from, _to) in chain {
            let step = self.find_step(from).expect("step resolved by plan_chain");
            data = (step.apply)(data).map_err(|reason| MigrationError::TransformFailed {
                from: step.from,
                to: step.to,
                reason,
            })?;
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bump(mut v: Value) -> Result<Value, String> {
        let next = v.get("v").and_then(Value::as_u64).unwrap_or(0) + 1;
        v["v"] = Value::from(next);
        Ok(v)
    }

    #[test]
    fn fail_closed_errors_list_known_versions() {
        const STEPS: &[MigrationStep] = &[
            MigrationStep {
                from: 1,
                to: 2,
                apply: bump,
            },
            MigrationStep {
                from: 3,
                to: 4,
                apply: bump,
            },
        ];
        let table = MigrationTable::new(STEPS);
        assert_eq!(table.known_versions(), vec![1, 2, 3, 4]);

        let newer = table.plan_chain(9, 4).unwrap_err();
        assert!(matches!(
            newer,
            MigrationError::NewerThanBuild {
                found: 9,
                target: 4,
                ..
            }
        ));
        assert!(newer.to_string().contains("[1, 2, 3, 4]"), "{newer}");

        let unknown = table.plan_chain(0, 4).unwrap_err();
        assert!(matches!(
            unknown,
            MigrationError::UnknownVersion {
                found: 0,
                target: 4,
                ..
            }
        ));
        assert!(unknown.to_string().contains("[1, 2, 3, 4]"), "{unknown}");

        let missing = table.plan_chain(1, 4).unwrap_err();
        assert!(matches!(
            missing,
            MigrationError::MissingStep {
                from: 2,
                target: 4,
                ..
            }
        ));
        assert!(missing.to_string().contains("[1, 2, 3, 4]"), "{missing}");
    }
}
