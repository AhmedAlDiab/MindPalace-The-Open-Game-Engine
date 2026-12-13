//! Canonical state-JSON diffing for agents.
//!
//! `mp diff` and `mp sim --expect-state` must never make an agent read a
//! 26–70 KB state dump. This module reports only the first `limit` differing
//! JSON-pointer paths, each with a deliberately brief `expected`/`actual` pair,
//! plus the total leaf count so a caller knows how much detail was withheld.
//!
//! Values are abbreviated in [`DiffEntry`] (strings cut at 64 chars, containers
//! at 8 entries) so one entry stays under a few hundred bytes. Totals are always
//! exact: truncation never hides *how many* things differ.

use serde_json::{Map, Value};

/// Default number of differing paths reported by a diff.
pub const DEFAULT_DIFF_LIMIT: usize = 16;
/// Longest string kept verbatim inside a diff entry.
const MAX_STRING: usize = 64;
/// Longest array kept verbatim inside a diff entry.
const MAX_ITEMS: usize = 8;

/// One differing JSON-pointer path.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffEntry {
    /// RFC 6901 JSON pointer into the compared document.
    pub path: String,
    /// Abbreviated left-hand value.
    pub expected: Value,
    /// Abbreviated right-hand value.
    pub actual: Value,
}

/// The first `limit` differences plus the exact total.
#[derive(Clone, Debug, PartialEq)]
pub struct StateDiff {
    /// Number of differing leaves in the whole document.
    pub total: usize,
    /// At most `limit` entries, in document order.
    pub first: Vec<DiffEntry>,
    /// Whether `total` exceeds the reported entries.
    pub truncated: bool,
}

impl StateDiff {
    /// Whether the two documents are identical.
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Build the stable `mp diff --json` envelope.
    pub fn to_json(&self, left: &str, right: &str) -> Value {
        let diffs: Vec<Value> = self
            .first
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "path": entry.path,
                    "expected": entry.expected,
                    "actual": entry.actual,
                })
            })
            .collect();
        serde_json::json!({
            // Exit 3 must never look like success to an agent.
            "ok": self.total == 0,
            "a": left,
            "b": right,
            "total": self.total,
            "truncated": self.truncated,
            "diffs": diffs,
        })
    }
}

/// Compare two serialized canonical state documents.
pub fn diff_state_json(
    expected: &str,
    actual: &str,
    limit: usize,
) -> Result<StateDiff, serde_json::Error> {
    let expected: Value = serde_json::from_str(expected)?;
    let actual: Value = serde_json::from_str(actual)?;
    Ok(diff_values(&expected, &actual, limit))
}

/// Compare two parsed JSON documents.
pub fn diff_values(expected: &Value, actual: &Value, limit: usize) -> StateDiff {
    let mut walker = Walker {
        limit,
        total: 0,
        first: Vec::new(),
    };
    walker.walk("", expected, actual);
    StateDiff {
        total: walker.total,
        truncated: walker.total > walker.first.len(),
        first: walker.first,
    }
}

struct Walker {
    limit: usize,
    total: usize,
    first: Vec<DiffEntry>,
}

impl Walker {
    fn optional(&mut self, path: &str, left: Option<&Value>, right: Option<&Value>) {
        match (left, right) {
            (Some(a), Some(b)) => self.walk(path, a, b),
            (None, None) => (),
            _ => self.record(
                path,
                left.unwrap_or(&Value::Null),
                right.unwrap_or(&Value::Null),
            ),
        }
    }
    fn walk(&mut self, path: &str, expected: &Value, actual: &Value) {
        if expected == actual {
            return;
        }
        match (expected, actual) {
            (Value::Object(left), Value::Object(right)) => {
                let mut keys: Vec<&String> = left.keys().chain(right.keys()).collect();
                keys.sort_unstable();
                keys.dedup();
                for key in keys {
                    let child = format!("{path}/{}", escape(key));
                    self.optional(&child, left.get(key), right.get(key));
                }
            }
            (Value::Array(left), Value::Array(right)) => {
                for index in 0..left.len().max(right.len()) {
                    let child = format!("{path}/{index}");
                    self.optional(&child, left.get(index), right.get(index));
                }
            }
            _ => self.record(path, expected, actual),
        }
    }
    fn record(&mut self, path: &str, expected: &Value, actual: &Value) {
        self.total += 1;
        if self.first.len() < self.limit {
            self.first.push(DiffEntry {
                path: path.to_owned(),
                expected: brief(expected),
                actual: brief(actual),
            });
        }
    }
}

/// RFC 6901 escaping for one reference token.
fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// Abbreviate a value so one diff entry stays small.
fn brief(value: &Value) -> Value {
    match value {
        Value::String(text) if text.chars().count() > MAX_STRING => {
            let mut cut: String = text.chars().take(MAX_STRING).collect();
            cut.push('…');
            Value::String(cut)
        }
        Value::Array(items) if items.len() > MAX_ITEMS => {
            let mut out: Vec<Value> = items.iter().take(MAX_ITEMS - 1).map(brief).collect();
            out.push(Value::String(format!(
                "…{} more",
                items.len() + 1 - MAX_ITEMS
            )));
            Value::Array(out)
        }
        Value::Object(map) if map.len() > MAX_ITEMS => {
            let mut out = Map::new();
            for (key, item) in map.iter().take(MAX_ITEMS - 1) {
                out.insert(key.clone(), brief(item));
            }
            out.insert(
                "…".to_owned(),
                Value::String(format!("{} more keys", map.len() + 1 - MAX_ITEMS)),
            );
            Value::Object(out)
        }
        _ => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(left: &str, right: &str) -> StateDiff {
        diff_state_json(left, right, DEFAULT_DIFF_LIMIT).expect("valid JSON")
    }

    #[test]
    fn identical_documents_have_no_differences() {
        let text = r#"{"tick":600,"entities":[{"id":1,"x":2.0}]}"#;
        let result = diff(text, text);
        assert!(result.is_empty(), "{result:?}");
        assert!(result.first.is_empty());
        assert!(!result.truncated);
    }

    #[test]
    fn nested_scalar_changes_report_document_order_paths() {
        let left = r#"{"tick":1,"entities":[{"id":1,"x":2.0},{"id":2,"x":3.0}]}"#;
        let right = r#"{"tick":2,"entities":[{"id":1,"x":2.0},{"id":2,"x":4.0}]}"#;
        let result = diff(left, right);
        assert_eq!(result.total, 2);
        let paths: Vec<&str> = result.first.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, vec!["/entities/1/x", "/tick"]);
        assert_eq!(result.first[0].expected, serde_json::json!(3.0));
        assert_eq!(result.first[0].actual, serde_json::json!(4.0));
    }

    #[test]
    fn missing_keys_compare_against_null() {
        let result = diff(r#"{"a":1}"#, r#"{"a":1,"b":2}"#);
        assert_eq!(result.total, 1);
        assert_eq!(result.first[0].path, "/b");
        assert_eq!(result.first[0].expected, Value::Null);
    }

    #[test]
    fn long_arrays_are_truncated_per_entry_but_totals_stay_exact() {
        // A whole array can only appear inside one entry when the two sides
        // disagree on shape (array vs scalar); element-wise diffs walk instead.
        let left = serde_json::json!({ "v": (0..40).collect::<Vec<i32>>() });
        let right = serde_json::json!({ "v": 0 });
        let result = diff_values(&left, &right, 1);
        assert_eq!(result.total, 1);
        assert_eq!(result.first.len(), 1);
        let Value::Array(items) = &result.first[0].expected else {
            panic!("expected an array, got {:?}", result.first[0].expected);
        };
        assert_eq!(items.len(), MAX_ITEMS);
        assert_eq!(items[MAX_ITEMS - 1], Value::String("…33 more".to_owned()));
    }

    #[test]
    fn elementwise_array_diffs_keep_the_exact_total() {
        let left = serde_json::json!({ "v": (0..40).collect::<Vec<i32>>() });
        let right = serde_json::json!({ "v": (100..140).collect::<Vec<i32>>() });
        let result = diff_values(&left, &right, 1);
        assert_eq!(result.total, 40);
        assert_eq!(result.first.len(), 1);
        assert!(result.truncated);
        assert_eq!(result.first[0].path, "/v/0");
    }

    #[test]
    fn pointer_tokens_escape_tilde_and_slash() {
        let result = diff(r#"{"a/b":1,"c~d":2}"#, r#"{"a/b":9,"c~d":8}"#);
        let paths: Vec<&str> = result.first.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, vec!["/a~1b", "/c~0d"]);
    }

    #[test]
    fn json_envelope_is_self_describing() {
        let result = diff(r#"{"tick":1}"#, r#"{"tick":2}"#);
        let json = result.to_json("a.json", "b.json");
        assert_eq!(json["total"], 1);
        assert_eq!(json["ok"], false, "divergence is never `ok: true`");
        assert_eq!(json["truncated"], false);
        let same = diff(r#"{"tick":1}"#, r#"{"tick":1}"#);
        assert_eq!(same.to_json("a.json", "a.json")["ok"], true);
        assert_eq!(json["diffs"][0]["path"], "/tick");
    }

    #[test]
    fn invalid_json_is_reported() {
        assert!(diff_state_json("{", "{}", 4).is_err());
    }
}

#[test]
fn missing_array_element_differs_from_explicit_null() {
    assert_eq!(diff_state_json("[]", "[null]", 1).unwrap().total, 1);
}
#[test]
fn missing_object_key_differs_from_explicit_null() {
    assert_eq!(diff_state_json(r#"{"a":null}"#, "{}", 1).unwrap().total, 1);
}
