//! Lazy canonical JSON serialization for Lua `state` tables.
//!
//! Invoked only inside `GameApp::snapshot()`, never on the 60 Hz tick path.
//! Sorts object keys deterministically, tags non-finite floats distinctly
//! (`nan` / `inf` / `-inf`), rejects cyclic tables, bounds recursive nesting,
//! and rejects non-data Lua values (functions, threads, userdata).

use std::collections::BTreeMap;

use mlua::{Table, Value};
use serde_json::{Map, Number, Value as JsonValue};

use crate::ScriptError;

/// Maximum table nesting depth accepted while serializing script state.
pub const MAX_STATE_DEPTH: usize = 64;

/// Convert a Lua [`Value`] into canonical deterministic JSON.
pub fn lua_value_to_canonical_json(value: &Value) -> Result<JsonValue, ScriptError> {
    let mut active_tables = Vec::new();
    convert(value, &mut active_tables, 0)
}

fn convert(
    value: &Value,
    active_tables: &mut Vec<usize>,
    depth: usize,
) -> Result<JsonValue, ScriptError> {
    match value {
        Value::Nil => Ok(JsonValue::Null),
        Value::Boolean(b) => Ok(JsonValue::Bool(*b)),
        Value::Integer(i) => Ok(JsonValue::from(*i)),
        Value::Number(n)
            if n.is_finite()
                && n.fract() == 0.0
                && *n >= i64::MIN as f64
                && *n < i64::MAX as f64 =>
        {
            Ok(JsonValue::from(*n as i64))
        }
        Value::Number(n) => Ok(number_to_json(*n)),
        Value::String(s) => {
            let text = s
                .to_str()
                .map_err(|err| ScriptError::Serialization(format!("non-utf8 string: {err}")))?;
            Ok(JsonValue::String(text.to_owned()))
        }
        Value::Table(table) => convert_table(table, active_tables, depth),
        Value::Function(_) => Err(ScriptError::Serialization(
            "cannot serialize Lua function in state".to_owned(),
        )),
        Value::Thread(_) => Err(ScriptError::Serialization(
            "cannot serialize Lua thread in state".to_owned(),
        )),
        Value::UserData(_) | Value::LightUserData(_) => Err(ScriptError::Serialization(
            "cannot serialize Lua userdata in state".to_owned(),
        )),
        other => Err(ScriptError::Serialization(format!(
            "unsupported Lua value type in state: {}",
            other.type_name()
        ))),
    }
}

fn number_to_json(n: f64) -> JsonValue {
    if n.is_nan() {
        return non_finite_tag("nan");
    }
    if n.is_infinite() {
        return non_finite_tag(if n.is_sign_negative() { "-inf" } else { "inf" });
    }
    let normalized = if n == 0.0 { 0.0 } else { n };
    Number::from_f64(normalized)
        .map(JsonValue::Number)
        .unwrap_or_else(|| non_finite_tag("nan"))
}

fn non_finite_tag(kind: &str) -> JsonValue {
    let mut map = Map::new();
    map.insert("$non_finite".to_owned(), JsonValue::String(kind.to_owned()));
    JsonValue::Object(map)
}

fn convert_table(
    table: &Table,
    active_tables: &mut Vec<usize>,
    depth: usize,
) -> Result<JsonValue, ScriptError> {
    let ptr = table.to_pointer() as usize;
    if active_tables.contains(&ptr) {
        return Err(ScriptError::Serialization(
            "cyclic table detected in state".to_owned(),
        ));
    }
    if depth >= MAX_STATE_DEPTH {
        return Err(ScriptError::Serialization(format!(
            "state nesting exceeds maximum depth of {MAX_STATE_DEPTH}"
        )));
    }
    active_tables.push(ptr);
    let result = convert_table_inner(table, active_tables, depth + 1);
    active_tables.pop();
    result
}

fn convert_table_inner(
    table: &Table,
    active_tables: &mut Vec<usize>,
    depth: usize,
) -> Result<JsonValue, ScriptError> {
    let mut entries = BTreeMap::<String, JsonValue>::new();
    let mut int_keys = Vec::<(i64, JsonValue)>::new();
    let mut all_positive_ints = true;
    let mut count = 0_usize;

    for pair in table.pairs::<Value, Value>() {
        let (k, v) =
            pair.map_err(|err| ScriptError::Serialization(format!("table iteration: {err}")))?;
        let json_v = convert(&v, active_tables, depth)?;
        count += 1;
        match k {
            Value::Integer(i) if i >= 1 && all_positive_ints => {
                // `mlua::Integer` is `i32` on wasm32 and `i64` on 64-bit native.
                #[allow(clippy::useless_conversion)]
                let key = i64::from(i);
                int_keys.push((key, json_v.clone()));
                insert_unique(&mut entries, i.to_string(), json_v)?;
            }
            Value::Number(n)
                if n.is_finite() && n.fract() == 0.0 && n >= 1.0 && all_positive_ints =>
            {
                if n >= i64::MAX as f64 {
                    all_positive_ints = false;
                    insert_unique(&mut entries, format_number_key(n), json_v)?;
                    continue;
                }
                let i = n as i64;
                int_keys.push((i, json_v.clone()));
                insert_unique(&mut entries, i.to_string(), json_v)?;
            }
            Value::String(s) => {
                all_positive_ints = false;
                let key = s
                    .to_str()
                    .map_err(|err| ScriptError::Serialization(format!("non-utf8 key: {err}")))?
                    .to_owned();
                insert_unique(&mut entries, key, json_v)?;
            }
            Value::Integer(i) => {
                all_positive_ints = false;
                insert_unique(&mut entries, i.to_string(), json_v)?;
            }
            Value::Number(n) => {
                all_positive_ints = false;
                insert_unique(&mut entries, format_number_key(n), json_v)?;
            }
            Value::Boolean(b) => {
                all_positive_ints = false;
                insert_unique(&mut entries, b.to_string(), json_v)?;
            }
            other => {
                return Err(ScriptError::Serialization(format!(
                    "unsupported Lua table key type: {}",
                    other.type_name()
                )));
            }
        }
    }

    if count > 0 && all_positive_ints {
        int_keys.sort_by_key(|(i, _)| *i);
        let dense = int_keys
            .iter()
            .enumerate()
            .all(|(idx, (k, _))| *k == (idx as i64) + 1);
        if dense {
            return Ok(JsonValue::Array(
                int_keys.into_iter().map(|(_, v)| v).collect(),
            ));
        }
    }

    let mut map = Map::new();
    for (k, v) in entries {
        map.insert(k, v);
    }
    Ok(JsonValue::Object(map))
}

fn insert_unique(
    entries: &mut BTreeMap<String, JsonValue>,
    key: String,
    value: JsonValue,
) -> Result<(), ScriptError> {
    if entries.insert(key.clone(), value).is_some() {
        return Err(ScriptError::Serialization(format!(
            "colliding canonical table key: {key}"
        )));
    }
    Ok(())
}

fn format_number_key(n: f64) -> String {
    if n.is_nan() {
        "nan".to_owned()
    } else if n == f64::INFINITY {
        "inf".to_owned()
    } else if n == f64::NEG_INFINITY {
        "-inf".to_owned()
    } else if n == 0.0 {
        "0".to_owned()
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ScriptConfig, ScriptVm};

    fn nested_json(tables: usize, close_cycle: bool) -> Result<JsonValue, ScriptError> {
        let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
        let source = format!(
            "local root = {{}} local cur = root for i = 2, {tables} do cur.child = {{}} cur = cur.child end {} return root",
            if close_cycle { "cur.child = root" } else { "" }
        );
        let value = vm.eval_chunk("state.luau", &source).expect("eval");
        lua_value_to_canonical_json(&value)
    }

    #[test]
    fn deep_acyclic_state_is_bounded_by_deterministic_depth_limit() {
        assert!(nested_json(MAX_STATE_DEPTH, false).is_ok());
        assert!(matches!(
            nested_json(MAX_STATE_DEPTH + 1, false),
            Err(ScriptError::Serialization(message))
                if message == format!("state nesting exceeds maximum depth of {MAX_STATE_DEPTH}")
        ));
    }

    #[test]
    fn cycle_detection_wins_over_depth_limit() {
        assert!(matches!(
            nested_json(MAX_STATE_DEPTH, true),
            Err(ScriptError::Serialization(message))
                if message == "cyclic table detected in state"
        ));
    }
}
