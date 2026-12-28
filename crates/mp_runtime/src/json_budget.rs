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
/// the detail that goes. Oversized arrays and scalars are wrapped in a
/// truncated envelope and shortened to fit [`STDOUT_JSON_CAP_BYTES`].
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
    let map = match value {
        Value::Object(map) => map,
        Value::Array(items) => {
            let reserved = envelope_bytes(full);
            let budget = STDOUT_JSON_CAP_BYTES.saturating_sub(reserved);
            let mut kept_items = Vec::new();
            for item in items {
                let mut candidate = kept_items.clone();
                candidate.push(item);
                let mut wrap = Map::new();
                wrap.insert("items".to_owned(), Value::Array(candidate.clone()));
                if measure(&Value::Object(wrap)) > budget {
                    break;
                }
                kept_items = candidate;
            }
            let mut kept = Map::new();
            kept.insert("items".to_owned(), Value::Array(kept_items));
            let kept_bytes = measure(&Value::Object(kept.clone()));
            let omitted = full.saturating_sub(kept_bytes);
            kept.insert(TRUNCATED_KEY.to_owned(), Value::Bool(true));
            kept.insert(OMITTED_KEY.to_owned(), Value::from(omitted));
            kept.insert(HINT_KEY.to_owned(), Value::String(HINT.to_owned()));
            return Budget {
                value: Value::Object(kept),
                truncated: true,
                omitted_bytes: omitted,
            };
        }
        scalar => {
            let reserved = envelope_bytes(full);
            let budget = STDOUT_JSON_CAP_BYTES.saturating_sub(reserved);
            let mut kept = Map::new();
            kept.insert("value".to_owned(), scalar);
            fit_scalars(&mut kept, budget);
            let kept_bytes = measure(&Value::Object(kept.clone()));
            let omitted = full.saturating_sub(kept_bytes);
            kept.insert(TRUNCATED_KEY.to_owned(), Value::Bool(true));
            kept.insert(OMITTED_KEY.to_owned(), Value::from(omitted));
            kept.insert(HINT_KEY.to_owned(), Value::String(HINT.to_owned()));
            return Budget {
                value: Value::Object(kept),
                truncated: true,
                omitted_bytes: omitted,
            };
        }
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

    // Admission is measured, never estimated: insert the candidate and pretty
    // print the whole object, then roll back if the bytes no longer fit (the
    // reserve already covers the truncation metadata keys). Containers are
    // sorted cheapest-first, so the first miss means no later one fits either.
    for (key, item) in containers {
        let mut candidate = kept.clone();
        candidate.insert(key, item);
        let value = Value::Object(candidate);
        if measure(&value) > budget {
            break;
        }
        kept = match value {
            Value::Object(map) => map,
            _ => unreachable!("candidate is always an object"),
        };
    }
    let kept_bytes = measure(&Value::Object(kept.clone()));
    let omitted = full.saturating_sub(kept_bytes);
    if omitted == 0 {
        // Nothing was withheld, so never claim truncation with zero bytes.
        return Budget {
            value: Value::Object(kept),
            truncated: false,
            omitted_bytes: 0,
        };
    }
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
#[path = "json_budget_tests.rs"]
mod tests;
