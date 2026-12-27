//! Shared deterministic monkey-fuzzing types and bounded ddmin shrinking.

use serde::{Deserialize, Serialize};

/// Maximum replay probes allowed during delta-shrinking.
pub const MAX_SHRINK_PROBES: usize = 64;

/// Kind of deterministic fault detected during fuzzing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FuzzFaultKind {
    /// Panic variant.
    Panic,
    /// Nan transform variant.
    NanTransform,
    /// Nan camera variant.
    NanCamera,
    /// Stuck modal variant.
    StuckModal,
}

/// Fault record emitted by `mp fuzz`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuzzFault {
    /// Kind.
    pub kind: FuzzFaultKind,
    /// Tick.
    pub tick: u64,
    /// Message.
    pub message: String,
}

/// Compact deterministic monkey action kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonkeyActionKind {
    /// Tap variant.
    Tap,
    /// Drag variant.
    Drag,
    /// Back variant.
    Back,
    /// Wait variant.
    Wait,
}

/// One deterministic monkey action scheduled for `tick`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonkeyAction {
    /// Tick.
    pub tick: u64,
    /// Kind.
    pub kind: MonkeyActionKind,
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// X2.
    pub x2: f32,
    /// Y2.
    pub y2: f32,
}

/// Deterministic binary ddmin delta-shrinker bounded to `max_probes` evaluations.
///
/// Assumes `events` already reproduces the failure. Returns a smaller slice
/// (or empty slice if the fault reproduces with zero events) that still fails.
pub fn ddmin_shrink<T: Clone>(
    events: &[T],
    max_probes: usize,
    mut fails: impl FnMut(&[T]) -> bool,
) -> Vec<T> {
    if events.is_empty() || max_probes == 0 {
        return Vec::new();
    }
    let mut probes = 1usize;
    if fails(&[]) {
        return Vec::new();
    }
    let mut current = events.to_vec();
    let mut gran = 2usize;
    while current.len() >= 2 && probes < max_probes {
        let len = current.len();
        let chunk = len.div_ceil(gran);
        let cur_gran = gran;
        let mut reduced = false;
        for i in 0..cur_gran {
            let start = (i * chunk).min(len);
            let end = (start + chunk).min(len);
            if start >= end {
                continue;
            }
            let mut complement = Vec::with_capacity(len - (end - start));
            complement.extend_from_slice(&current[..start]);
            complement.extend_from_slice(&current[end..]);
            probes += 1;
            if fails(&complement) {
                current = complement;
                gran = (gran - 1).max(2);
                reduced = true;
                break;
            }
            if probes >= max_probes {
                break;
            }
        }
        if !reduced {
            if gran >= len {
                break;
            }
            gran = (gran * 2).min(len);
        }
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ddmin_shrinks_to_minimal_failing_event() {
        let events: Vec<u32> = (0..16).collect();
        let mut calls = 0usize;
        let shrunk = ddmin_shrink(&events, MAX_SHRINK_PROBES, |cand| {
            calls += 1;
            cand.contains(&11)
        });
        assert_eq!(shrunk, vec![11]);
        assert!(calls <= MAX_SHRINK_PROBES);
    }

    #[test]
    fn ddmin_returns_empty_when_fault_needs_no_events() {
        let events: Vec<u32> = vec![1, 2, 3];
        let shrunk = ddmin_shrink(&events, MAX_SHRINK_PROBES, |_| true);
        assert!(shrunk.is_empty());
    }
}
