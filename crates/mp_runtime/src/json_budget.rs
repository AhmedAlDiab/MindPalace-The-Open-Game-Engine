//! Bounded stdout envelopes for `mp --json` and the game binary's `--json`.
//!
//! Every machine-readable payload an agent reads is capped at
//! [`STDOUT_JSON_CAP_BYTES`] unless the caller passes `--verbose`. Over-cap
//! payloads are replaced by a valid envelope that keeps every cheap scalar,
//! reports exactly how many bytes were withheld, and names the escape hatch —
//! so a runaway array can never silently blow an agent's context budget.
//!
//! Sizes are measured on the *pretty-printed* form, which is what `mp` prints,
//! so the bound holds on the exact bytes a reader receives. The envelope key is
//! `payload_truncated`, never `truncated`, because `mp validate` and `mp diff`
//! own a `truncated` field of their own.
//!
//! Measurement happens when a command *prints*, never in a hot loop.

use serde_json::{Map, Value};

/// Maximum serialized size of a non-verbose `--json` payload.
pub const STDOUT_JSON_CAP_BYTES: usize = 32 * 1024;

/// Envelope key that says containers were withheld.
const TRUNCATED_KEY: &str = "payload_truncated";
/// Envelope key that counts the bytes withheld.
const OMITTED_KEY: &str = "omitted_bytes";
/// Envelope key that names the escape hatch.
const HINT_KEY: &str = "hint";
/// The escape-hatch text.
const HINT: &str = "rerun with --verbose for the full payload";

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

/// Size of a value once serialized exactly as `mp` prints it.
fn measure(value: &Value) -> usize {
    serde_json::to_string_pretty(value)
        .map(|text| text.len())
        .unwrap_or(0)
}

/// Size of the envelope keys themselves, which every truncated payload pays.
fn envelope_bytes(omitted_hint: usize) -> usize {
    let envelope = serde_json::json!({
        TRUNCATED_KEY: true,
        OMITTED_KEY: omitted_hint,
        HINT_KEY: HINT,
    });
    measure(&envelope)
}

/// Longest string scalar key, if one is still long enough to shorten.
fn longest_string(map: &Map<String, Value>) -> Option<String> {
    map.iter()
        .filter_map(|(key, item)| match item {
            Value::String(text) if !text.is_empty() => Some((key.clone(), text.len())),
            _ => None,
        })
        .max_by_key(|(_, len)| *len)
        .map(|(key, _)| key)
}

/// Cut one string scalar in half on a UTF-8 boundary.
fn halve_string(map: &mut Map<String, Value>, key: &str) {
    if let Some(Value::String(text)) = map.get_mut(key) {
        let mut cut = text.len() / 2;
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
    }
}

/// Largest scalar (by measured size) that can still be dropped.
fn largest_scalar(map: &Map<String, Value>) -> Option<String> {
    map.iter()
        .filter_map(|(key, item)| match item {
            Value::Object(_) | Value::Array(_) => None,
            _ => Some((key.clone(), measure(item) + key.len())),
        })
        .max_by_key(|(_, size)| *size)
        .map(|(key, _)| key)
}

/// Guarantee the kept payload fits `budget`: shorten strings, then drop the
/// largest scalar as a last resort. `ok`, `state_hash` and friends live in the
/// shortest keys, so they are the last to go and normally never do.
fn fit_scalars(map: &mut Map<String, Value>, budget: usize) {
    while measure(&Value::Object(map.clone())) > budget {
        let Some(key) = longest_string(map) else {
            break;
        };
        halve_string(map, &key);
    }
    while measure(&Value::Object(map.clone())) > budget {
        let Some(key) = largest_scalar(map) else {
            break;
        };
        map.remove(&key);
    }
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

    let reserved = envelope_bytes(full);
    let budget = STDOUT_JSON_CAP_BYTES.saturating_sub(reserved);

    let mut kept = Map::new();
    for (key, item) in scalars {
        kept.insert(key, item);
    }
    // Scalar fields alone can exceed the cap; shorten them so the envelope
    // still fits.
    fit_scalars(&mut kept, budget);

    let mut kept_bytes = measure(&Value::Object(kept.clone()));
    for (key, item) in containers {
        let added = measure(&item) + key.len() + 6;
        if kept_bytes + added <= budget {
            kept.insert(key, item);
            kept_bytes = measure(&Value::Object(kept.clone()));
        }
    }
    let omitted = full.saturating_sub(kept_bytes);
    kept.insert(TRUNCATED_KEY.to_owned(), Value::Bool(true));
    kept.insert(OMITTED_KEY.to_owned(), Value::from(omitted));
    kept.insert(HINT_KEY.to_owned(), Value::String(HINT.to_owned()));
    Budget {
        value: Value::Object(kept),
        truncated: true,
        omitted_bytes: omitted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pretty_len(value: &Value) -> usize {
        serde_json::to_string_pretty(value).unwrap().len()
    }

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
        assert_eq!(value["payload_truncated"], true);
        assert!(value.get("truncated").is_none(), "no key collision");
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
    fn an_oversized_scalar_is_shortened_until_it_fits() {
        let big = serde_json::json!({
            "ok": false,
            "message": "x".repeat(200_000),
            "tick": 7,
        });
        let budget = enforce(big, false);
        assert!(budget.truncated);
        let value = &budget.value;
        assert!(measure(value) <= STDOUT_JSON_CAP_BYTES);
        assert!(
            value["message"].as_str().is_some(),
            "scalar survives shortened"
        );
        assert_eq!(value["tick"], 7);
        assert_eq!(value["payload_truncated"], true);
    }

    #[test]
    fn non_object_payloads_are_left_alone() {
        let budget = enforce(serde_json::json!([1, 2, 3]), false);
        assert!(budget.is_complete());
    }

    #[test]
    fn measurement_matches_pretty_printed_length() {
        let value = serde_json::json!({ "a": 1, "b": [1, 2, 3] });
        assert_eq!(measure(&value), pretty_len(&value));
    }
}
