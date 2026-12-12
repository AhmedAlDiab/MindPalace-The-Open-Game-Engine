//! Compact JSON output helpers for diagnostic commands.

use serde_json::{Value, json};

pub fn fit_json(mut value: Value, array_key: Option<&str>, budget: usize) -> Value {
    if size(&value) <= budget {
        return value;
    }
    if let Some(key) = array_key {
        loop {
            let can_pop = matches!(value.get(key), Some(Value::Array(items)) if !items.is_empty());
            if size(&value) <= budget || !can_pop {
                break;
            }
            if let Some(Value::Array(items)) = value.get_mut(key) {
                items.pop();
            }
        }
        if let Value::Object(object) = &mut value {
            object.insert("truncated".to_owned(), Value::Bool(true));
        }
    }
    if size(&value) > budget {
        return json!({
            "ok": value.get("ok").cloned().unwrap_or(Value::Bool(false)),
            "truncated": true,
        });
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
