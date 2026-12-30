//! Extensible bounded `"Custom"` JSON component map for Scene v1 entities.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ValidationReport;

/// Maximum number of top-level keys allowed inside one entity's `"Custom"` map.
pub const MAX_CUSTOM_KEYS: usize = 64;
/// Maximum UTF-8 byte length of any key inside `"Custom"`.
pub const MAX_CUSTOM_KEY_BYTES: usize = 64;
/// Maximum nesting depth allowed inside `"Custom"` values.
pub const MAX_CUSTOM_DEPTH: usize = 8;

/// Deterministic, key-sorted extensible JSON component bag attached via
/// `"Custom"` on Scene v1 entities.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct CustomData(pub BTreeMap<String, Value>);

impl CustomData {
    /// Borrow the underlying deterministic `BTreeMap`.
    pub fn as_map(&self) -> &BTreeMap<String, Value> {
        &self.0
    }

    /// Look up a custom property value by key.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// Number of top-level custom keys.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Return `true` when the custom map has no keys.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Validate bounds, key lengths, finite numbers, and nesting depth of `"Custom"`.
pub(crate) fn validate_custom(
    file: &str,
    base: &str,
    custom: &CustomData,
    report: &mut ValidationReport,
) {
    if custom.0.len() > MAX_CUSTOM_KEYS {
        report.error(
            file,
            base,
            "INVALID_VALUE",
            format!(
                "Custom component has {} keys, exceeding max {MAX_CUSTOM_KEYS}",
                custom.0.len()
            ),
        );
    }
    for (key, value) in &custom.0 {
        let path = format!("{base}.{key}");
        if key.is_empty() || key.len() > MAX_CUSTOM_KEY_BYTES {
            report.error(
                file,
                &path,
                "INVALID_VALUE",
                format!("Custom key length must be in 1..={MAX_CUSTOM_KEY_BYTES} bytes"),
            );
        }
        validate_value(file, &path, value, 1, report);
    }
}

fn validate_value(
    file: &str,
    path: &str,
    value: &Value,
    depth: usize,
    report: &mut ValidationReport,
) {
    if depth > MAX_CUSTOM_DEPTH {
        report.error(
            file,
            path,
            "INVALID_VALUE",
            format!("Custom nesting depth exceeds max {MAX_CUSTOM_DEPTH}"),
        );
        return;
    }
    match value {
        Value::Number(n) => {
            if n.as_f64().is_none_or(|f| !f.is_finite()) {
                report.error(file, path, "NON_FINITE", "Custom number must be finite");
            }
        }
        Value::Array(items) => {
            if !items.is_empty() && depth >= MAX_CUSTOM_DEPTH {
                report.error(
                    file,
                    path,
                    "INVALID_VALUE",
                    format!("Custom nesting depth exceeds max {MAX_CUSTOM_DEPTH}"),
                );
                return;
            }
            for (i, item) in items.iter().enumerate() {
                validate_value(file, &format!("{path}[{i}]"), item, depth + 1, report);
            }
        }
        Value::Object(map) => {
            if !map.is_empty() && depth >= MAX_CUSTOM_DEPTH {
                report.error(
                    file,
                    path,
                    "INVALID_VALUE",
                    format!("Custom nesting depth exceeds max {MAX_CUSTOM_DEPTH}"),
                );
                return;
            }
            for (k, v) in map {
                let child_path = format!("{path}.{k}");
                if k.is_empty() || k.len() > MAX_CUSTOM_KEY_BYTES {
                    report.error(
                        file,
                        &child_path,
                        "INVALID_VALUE",
                        format!("Custom key length must be in 1..={MAX_CUSTOM_KEY_BYTES} bytes"),
                    );
                }
                validate_value(file, &child_path, v, depth + 1, report);
            }
        }
        Value::Null | Value::Bool(_) | Value::String(_) => {}
    }
}
