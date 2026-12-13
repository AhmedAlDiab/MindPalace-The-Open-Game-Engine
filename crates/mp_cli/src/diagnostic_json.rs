//! Compact JSON output helpers for diagnostic commands.

use serde_json::Value;

pub fn fit_json(mut value: Value, array_key: Option<&str>, budget: usize) -> Value {
    if size(&value) <= budget {
        return value;
    }
    let mut dropped = false;
    if let Some(key) = array_key {
        // Account for the marker while deciding how many samples fit.
        value["truncated"] = Value::Bool(true);
        let mut bytes = size(&value);
        if let Some(Value::Array(items)) = value.get_mut(key) {
            let count = items.len();
            let mut remove = 0;
            while bytes > budget && remove < count {
                let index = if key == "ticks" {
                    remove
                } else {
                    count - remove - 1
                };
                bytes = bytes.saturating_sub(size(&items[index]) + usize::from(remove + 1 < count));
                remove += 1;
            }
            if key == "ticks" {
                items.drain(..remove);
            } else {
                items.truncate(count - remove);
            }
            dropped = remove != 0;
        }
        if !dropped && let Value::Object(object) = &mut value {
            object.remove("truncated");
        }
        // Scalar metadata may itself exceed the budget; keep its verdict, but
        // ensure no verbose samples survive an oversized envelope.
        if size(&value) > budget
            && let Some(Value::Array(items)) = value.get_mut(key)
        {
            items.clear();
        }
    } else if size(&value) > budget
        && let Value::Object(object) = &mut value
    {
        // Bisect has important scalar verdict fields. Drop its verbose detail
        // first rather than replacing the whole result with a lossy envelope.
        if object.remove("first_diff").is_some() {
            dropped = true;
        }
        if dropped {
            object.insert("truncated".to_owned(), Value::Bool(true));
        }
    }
    value
}

fn size(value: &Value) -> usize {
    serde_json::to_vec(value)
        .map(|bytes| bytes.len())
        .unwrap_or(usize::MAX)
}

pub fn print_json(value: Value, verbose: bool, array_key: Option<&str>, budget: usize) {
    let value = fit_json(value, array_key, if verbose { 32 * 1024 } else { budget });
    println!(
        "{}",
        serde_json::to_string(&value).expect("diagnostic JSON")
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn front_and_tail_trimming_fit_exact_serialized_budgets() {
        for key in ["ticks", "events"] {
            let source = json!({key: ["quote\"", "\\slash", "unicode 🦀", "tail"], "ok": true});
            let minimum = size(&json!({key: [], "ok": true, "truncated": true}));
            for budget in minimum..size(&source) {
                let result = fit_json(source.clone(), Some(key), budget);
                assert!(size(&result) <= budget);
                let kept = result[key].as_array().unwrap();
                let original = source[key].as_array().unwrap();
                let start = if key == "ticks" {
                    original.len() - kept.len()
                } else {
                    0
                };
                assert_eq!(kept.as_slice(), &original[start..start + kept.len()]);
            }
        }
    }

    #[test]
    fn trace_trims_oldest_samples_and_preserves_tail() {
        let value = fit_json(
            json!({"ticks": (0..100).collect::<Vec<_>>()}),
            Some("ticks"),
            100,
        );
        let ticks = value["ticks"].as_array().unwrap();
        assert_eq!(ticks.last().unwrap(), 99);
        assert_ne!(ticks.first().unwrap(), 0);
        assert_eq!(value["truncated"], true);
        assert!(size(&value) <= 100);
    }

    #[test]
    fn bisect_keeps_verdict_and_hashes_when_detail_is_oversized() {
        let mut value = json!({
            "ok": false, "first_tick": 17, "expected_hash": "left",
            "actual_hash": "right", "total_diffs_at_tick": 3,
            "first_diff": {"actual": "x".repeat(4000)}
        });
        value = fit_json(value, None, 1024);
        assert_eq!(value["first_tick"], 17);
        assert_eq!(value["expected_hash"], "left");
        assert_eq!(value["actual_hash"], "right");
        assert_eq!(value["total_diffs_at_tick"], 3);
        assert_eq!(value["truncated"], true);
        assert!(size(&value) <= 1024);
        assert!(
            fit_json(json!({"ok": true}), None, 1024)
                .get("truncated")
                .is_none()
        );
    }
}
