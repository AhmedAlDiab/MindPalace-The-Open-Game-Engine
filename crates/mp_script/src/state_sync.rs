//! Lazy canonical JSON serialization for Lua `state` tables.
//!
//! Invoked only inside `GameApp::snapshot()`, never on the 60 Hz tick path.
//! Sorts object keys deterministically, tags non-finite floats distinctly
//! (`nan` / `inf` / `-inf`), rejects cyclic tables, and rejects non-data
//! Lua values (functions, threads, userdata).

use std::collections::BTreeMap;

use mlua::{Table, Value};
use serde_json::{Map, Number, Value as JsonValue};

use crate::ScriptError;

/// Convert a Lua [`Value`] into canonical deterministic JSON.
pub fn lua_value_to_canonical_json(value: &Value) -> Result<JsonValue, ScriptError> {
    let mut active_tables = Vec::new();
    convert(value, &mut active_tables)
}

fn convert(value: &Value, active_tables: &mut Vec<usize>) -> Result<JsonValue, ScriptError> {
    match value {
        Value::Nil => Ok(JsonValue::Null),
        Value::Boolean(b) => Ok(JsonValue::Bool(*b)),
        Value::Integer(i) => Ok(JsonValue::from(*i)),
        Value::Number(n) => Ok(number_to_json(*n)),
        Value::String(s) => {
            let text = s
                .to_str()
                .map_err(|err| ScriptError::Serialization(format!("non-utf8 string: {err}")))?;
            Ok(JsonValue::String(text.to_owned()))
        }
        Value::Table(table) => convert_table(table, active_tables),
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

fn convert_table(table: &Table, active_tables: &mut Vec<usize>) -> Result<JsonValue, ScriptError> {
    let ptr = table.to_pointer() as usize;
    if active_tables.contains(&ptr) {
        return Err(ScriptError::Serialization(
            "cyclic table detected in state".to_owned(),
        ));
    }
    active_tables.push(ptr);
    let result = convert_table_inner(table, active_tables);
    active_tables.pop();
    result
}

fn convert_table_inner(
    table: &Table,
    active_tables: &mut Vec<usize>,
) -> Result<JsonValue, ScriptError> {
    let mut entries = BTreeMap::<String, JsonValue>::new();
    let mut int_keys = Vec::<(i64, JsonValue)>::new();
    let mut all_positive_ints = true;
    let mut count = 0_usize;

    for pair in table.pairs::<Value, Value>() {
        let (k, v) =
            pair.map_err(|err| ScriptError::Serialization(format!("table iteration: {err}")))?;
        let json_v = convert(&v, active_tables)?;
        count += 1;
        match k {
            Value::Integer(i) if i >= 1 && all_positive_ints => {
                int_keys.push((i, json_v.clone()));
                entries.insert(i.to_string(), json_v);
            }
            Value::Number(n)
                if n.is_finite() && n.fract() == 0.0 && n >= 1.0 && all_positive_ints =>
            {
                let i = n as i64;
                int_keys.push((i, json_v.clone()));
                entries.insert(i.to_string(), json_v);
            }
            Value::String(s) => {
                all_positive_ints = false;
                let key = s
                    .to_str()
                    .map_err(|err| ScriptError::Serialization(format!("non-utf8 key: {err}")))?
                    .to_owned();
                entries.insert(key, json_v);
            }
            Value::Integer(i) => {
                all_positive_ints = false;
                entries.insert(i.to_string(), json_v);
            }
            Value::Number(n) => {
                all_positive_ints = false;
                entries.insert(format!("{n}"), json_v);
            }
            Value::Boolean(b) => {
                all_positive_ints = false;
                entries.insert(b.to_string(), json_v);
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
