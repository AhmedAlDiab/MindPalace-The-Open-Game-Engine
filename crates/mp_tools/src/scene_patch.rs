//! Strict RFC 6902 JSON Patch (`add`/`remove`/`replace`/`test`) over plain
//! JSON values, plus the upsert used by `mp scene set`.
//!
//! Pointers are strict: they must be empty or start with `/`, `~` escapes are
//! validated, and array indices reject leading zeros. Numeric equality is
//! exact decimal equality — `1`, `1.0` and `1e2` compare by value without
//! rounding distinct integers beyond float precision.
use serde_json::Value;

mod helpers;
mod splice;
pub use splice::splice_document;

pub use helpers::{PointerDiagnosis, diagnose_pointer};
use helpers::{get_mut, get_ref, numbers_equal, parse_index, unescape_token};

/// Apply a whole patch in order atomically; on failure the document is left
/// untouched (no caller clone is required).
pub fn apply_patch(document: &mut Value, patch: &Value) -> Result<(), String> {
    apply_patch_diagnosed(document, patch).map_err(|(err, _)| err)
}

/// Apply a whole patch in order atomically, returning the intermediate
/// document state at the moment an operation fails so diagnostics reflect
/// earlier operations in the same patch.
pub fn apply_patch_diagnosed(document: &mut Value, patch: &Value) -> Result<(), (String, Value)> {
    let operations = match patch.as_array() {
        Some(ops) => ops,
        None => {
            return Err((
                "patch must be a JSON array of operations".to_owned(),
                document.clone(),
            ));
        }
    };
    let mut working = document.clone();
    for (index, operation) in operations.iter().enumerate() {
        if let Err(error) = apply_operation(&mut working, operation) {
            return Err((format!("patch operation {index} failed: {error}"), working));
        }
    }
    *document = working;
    Ok(())
}

/// Upsert `value` at `tokens`: object members are added or replaced, array
/// indices inside the array are replaced, `len`/`-` appends.
pub fn set_value(document: &mut Value, tokens: &[String], value: Value) -> Result<(), String> {
    if tokens.is_empty() {
        *document = value;
        return Ok(());
    }
    let (last, parents) = tokens.split_last().expect("non-empty tokens");
    let parent = get_mut(document, parents)?;
    match parent {
        Value::Object(map) => {
            map.insert(last.clone(), value);
            Ok(())
        }
        Value::Array(items) => {
            let len_token = items.len().to_string();
            if last == "-" || *last == len_token {
                items.push(value);
                return Ok(());
            }
            let index = parse_index(last)?;
            items
                .get_mut(index)
                .map(|slot| *slot = value)
                .ok_or_else(|| format!("array index {index} out of bounds"))?;
            Ok(())
        }
        _ => Err("parent of set target is not an object or array".to_owned()),
    }
}

/// Deep equality with exact numeric comparison.
pub fn values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => numbers_equal(a, b),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| values_equal(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| values_equal(value, other)))
        }
        _ => left == right,
    }
}

/// Parse an RFC 6901 pointer into reference tokens.
pub fn parse_pointer(pointer: &str) -> Result<Vec<String>, String> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    if !pointer.starts_with('/') {
        return Err(format!(
            "invalid JSON pointer `{pointer}`: must be empty or start with `/`"
        ));
    }
    pointer.split('/').skip(1).map(unescape_token).collect()
}

fn apply_operation(document: &mut Value, operation: &Value) -> Result<(), String> {
    let object = operation
        .as_object()
        .ok_or_else(|| "patch operation must be an object".to_owned())?;
    for key in object.keys() {
        if !matches!(key.as_str(), "op" | "path" | "value") {
            return Err(format!("patch operation has unexpected field `{key}`"));
        }
    }
    let op = object
        .get("op")
        .and_then(Value::as_str)
        .ok_or_else(|| "patch operation requires a string `op`".to_owned())?;
    let path = object
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "patch operation requires a string `path`".to_owned())?;
    let tokens = parse_pointer(path)?;
    match op {
        "add" => {
            let value = required_value(object)?;
            add_value(document, &tokens, value)
        }
        "remove" => {
            if object.contains_key("value") {
                return Err("`remove` operation must not carry a `value`".to_owned());
            }
            remove_value(document, &tokens)
        }
        "replace" => {
            let value = required_value(object)?;
            replace_value(document, &tokens, value)
        }
        "test" => {
            let value = required_value(object)?;
            let actual = get_ref(document, &tokens)?;
            if values_equal(actual, &value) {
                Ok(())
            } else {
                Err(format!("test failed at `{path}`"))
            }
        }
        other => Err(format!("unsupported patch operation `{other}`")),
    }
}

fn required_value(object: &serde_json::Map<String, Value>) -> Result<Value, String> {
    object
        .get("value")
        .cloned()
        .ok_or_else(|| "patch operation requires a `value`".to_owned())
}

fn add_value(document: &mut Value, tokens: &[String], value: Value) -> Result<(), String> {
    if tokens.is_empty() {
        *document = value;
        return Ok(());
    }
    let (last, parents) = tokens.split_last().expect("non-empty tokens");
    match get_mut(document, parents)? {
        Value::Object(map) => {
            map.insert(last.clone(), value);
            Ok(())
        }
        Value::Array(items) => {
            if last == "-" {
                items.push(value);
            } else {
                let index = parse_index(last)?;
                if index > items.len() {
                    return Err(format!("array index {index} out of bounds"));
                }
                items.insert(index, value);
            }
            Ok(())
        }
        _ => Err("parent of add target is not an object or array".to_owned()),
    }
}

fn remove_value(document: &mut Value, tokens: &[String]) -> Result<(), String> {
    if tokens.is_empty() {
        return Err("cannot remove the whole document".to_owned());
    }
    let (last, parents) = tokens.split_last().expect("non-empty tokens");
    match get_mut(document, parents)? {
        Value::Object(map) => map
            .remove(last)
            .map(|_| ())
            .ok_or_else(|| format!("path does not exist: `/{last}`")),
        Value::Array(items) => {
            let index = parse_index(last)?;
            if index >= items.len() {
                return Err(format!("array index {index} out of bounds"));
            }
            items.remove(index);
            Ok(())
        }
        _ => Err("parent of remove target is not an object or array".to_owned()),
    }
}

fn replace_value(document: &mut Value, tokens: &[String], value: Value) -> Result<(), String> {
    if tokens.is_empty() {
        *document = value;
        return Ok(());
    }
    let slot = get_mut(document, tokens)?;
    *slot = value;
    Ok(())
}
