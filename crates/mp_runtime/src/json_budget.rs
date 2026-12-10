//! Bounded stdout envelopes for `mp --json` and the game binary's `--json`.
//!
//! Every machine-readable payload an agent reads is capped at
//! [`STDOUT_JSON_CAP_BYTES`] unless the caller passes `--verbose`. Over-cap
//! payloads are replaced by a valid envelope that keeps every cheap scalar,
//! reports exactly how many bytes were withheld, and names the escape hatch —
//! so a runaway array can never silently blow an agent's context budget.
//!
//! Measurement happens when a command *prints*, never in a hot loop.

use serde_json::{Map, Value};

/// Maximum serialized size of a non-verbose `--json` payload.
pub const STDOUT_JSON_CAP_BYTES: usize = 32 * 1024;

/// The payload to print plus what it cost.
#[derive(Clone, Debug)]
pub struct Budget {
    /// Value to serialize.
    pub value: Value,
    /// Whether containers were withheld.
    pub truncated: bool,
    /// Bytes removed from the full payload.
    pub omitted_bytes: usize,
}

impl Budget {
    /// Whether the payload survived verbatim.
    pub fn is_complete(&self) -> bool {
        !self.truncated
    }
}

/// Size of a value once serialized.
fn measure(value: &Value) -> usize {
    serde_json::to_string(value)
        .map(|text| text.len())
        .unwrap_or(0)
}

/// Cap `value` unless `verbose` is set.
///
/// Object payloads keep every scalar (`ok`, `tick`, `state_hash`, …) and then
/// as many containers as fit, smallest first, so the most expensive detail is
/// the detail that goes. Non-object payloads are already bounded by their
/// producers and pass through untouched.
pub fn enforce(value: Value, verbose: bool) -> Budget {
    if verbose {
        return Budget {
            value,
            truncated: false,
            omitted_bytes: 0,
        };
    }
    let full = measure(&value);
    if full <= STDOUT_JSON_CAP_BYTES {
        return Budget {
            value,
            truncated: false,
            omitted_bytes: 0,
        };
    }
    let Value::Object(map) = value else {
        return Budget {
            value,
            truncated: false,
            omitted_bytes: 0,
        };
    };

    let mut scalars: Vec<(String, Value)> = Vec::new();
    let mut containers: Vec<(String, Value)> = Vec::new();
    for (key, item) in map {
        if matches!(item, Value::Object(_) | Value::Array(_)) {
            containers.push((key, item));
        } else {
            scalars.push((key, item));
        }
    }
    // Cheapest containers first: a `ui` summary survives, a 26 KB widget array
    // is the first thing shed.
    containers.sort_by_key(|(_, item)| measure(item));

    let mut kept = Map::new();
    for (key, item) in scalars {
        kept.insert(key, item);
    }
    let mut used = measure(&Value::Object(kept.clone()));
    let mut omitted = full.saturating_sub(used);
    for (key, item) in containers {
        let added = measure(&item) + key.len() + 6;
        // Leave room for the envelope keys themselves.
        if used + added + 128 <= STDOUT_JSON_CAP_BYTES {
            kept.insert(key, item);
            used += added;
            omitted = omitted.saturating_sub(added);
        }
    }
    kept.insert("truncated".to_owned(), Value::Bool(true));
    kept.insert("omitted_bytes".to_owned(), Value::from(omitted));
    kept.insert(
        "hint".to_owned(),
        Value::String("rerun with --verbose for the full payload".to_owned()),
    );
    Budget {
        value: Value::Object(kept),
        truncated: true,
        omitted_bytes: omitted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_payloads_pass_through_unchanged() {
        let value = serde_json::json!({ "ok": true, "tick": 600 });
        let budget = enforce(value.clone(), false);
        assert!(budget.is_complete());
        assert_eq!(budget.value, value);
        assert_eq!(budget.omitted_bytes, 0);
    }

    #[test]
    fn verbose_never_truncates() {
        let big = serde_json::json!({ "widgets": vec![1; 40_000] });
        let budget = enforce(big, true);
        assert!(budget.is_complete());
    }

    #[test]
    fn oversized_payload_keeps_scalars_and_reports_omitted_bytes() {
        let big = serde_json::json!({
            "ok": true,
            "tick": 600,
            "state_hash": "1781c3e031c5840f",
            "widgets": (0..2_000).map(|i| serde_json::json!({ "rect": [i, i, i, i] })).collect::<Vec<_>>(),
        });
        let budget = enforce(big, false);
        assert!(budget.truncated);
        assert!(budget.omitted_bytes > 0);
        let value = &budget.value;
        assert_eq!(value["ok"], true);
        assert_eq!(value["state_hash"], "1781c3e031c5840f");
        assert_eq!(value["truncated"], true);
        assert!(value.get("widgets").is_none(), "the big array is shed");
        assert!(measure(value) <= STDOUT_JSON_CAP_BYTES);
    }

    #[test]
    fn truncated_payload_stays_under_the_cap() {
        let big = serde_json::json!({
            "ok": true,
            "rows": (0..20_000).map(|i| serde_json::json!({ "id": i })).collect::<Vec<_>>(),
        });
        let budget = enforce(big, false);
        assert!(budget.truncated);
        assert!(measure(&budget.value) <= STDOUT_JSON_CAP_BYTES);
    }

    #[test]
    fn non_object_payloads_are_left_alone() {
        let budget = enforce(serde_json::json!([1, 2, 3]), false);
        assert!(budget.is_complete());
    }

    #[test]
    fn measurement_matches_serialized_length() {
        let value = serde_json::json!({ "a": 1 });
        assert_eq!(
            measure(&value),
            serde_json::to_string(&value).unwrap().len()
        );
    }
}
