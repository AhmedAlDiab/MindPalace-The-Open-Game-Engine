//! `mp schema <component>`: single-component introspection from `mp_tools` schemas.

use serde_json::{Value, json};

use crate::{CliError, EXIT_VALIDATION, print_json_with, suggest};

/// Entry point for `mp schema <component> [--3d] [--json] [--verbose]`.
pub(crate) fn run(args: &[String]) -> Result<u8, CliError> {
    let mut three_d = false;
    let mut json_output = false;
    let mut verbose = false;
    let mut name: Option<&str> = None;

    for arg in args {
        match arg.as_str() {
            "--3d" => three_d = true,
            "--json" => json_output = true,
            "--verbose" => verbose = true,
            other if other.starts_with('-') => {
                return Err(CliError::validation(format!(
                    "unknown `mp schema` flag `{other}`; expected `--3d`, `--json`, or `--verbose`"
                )));
            }
            other => {
                if name.is_some() {
                    return Err(CliError::validation(
                        "`mp schema <component>` accepts a single component name",
                    ));
                }
                name = Some(other);
            }
        }
    }

    let Some(query) = name else {
        return Err(CliError::validation(
            "usage: mp schema <digest|component> [--3d] [--json] [--verbose]",
        ));
    };
    let schema = if three_d {
        mp_tools::scene3d_schema_value()
    } else {
        mp_tools::scene_schema_value()
    };
    let defs = schema
        .get("definitions")
        .or_else(|| schema.get("$defs"))
        .and_then(Value::as_object)
        .ok_or_else(|| CliError::validation("schema has no definitions object"))?;

    let matched = defs
        .get_key_value(query)
        .or_else(|| defs.iter().find(|(k, _)| k.eq_ignore_ascii_case(query)));

    let Some((comp_name, def)) = matched else {
        let mut all_names: Vec<&str> = defs.keys().map(String::as_str).collect();
        all_names.sort_unstable();
        let did_you_mean = suggest::nearest_matches(query, &all_names, 3);
        let hint = if did_you_mean.is_empty() {
            format!("valid components: {}", all_names.join(", "))
        } else {
            format!(
                "did you mean `{}`? valid components: {}",
                did_you_mean[0],
                all_names.join(", ")
            )
        };
        let msg = format!("unknown component `{query}`");
        if json_output {
            print_json_with(
                &json!({
                    "ok": false,
                    "command": "schema",
                    "exit_code": EXIT_VALIDATION,
                    "error_code": "UNKNOWN_COMPONENT",
                    "error": msg,
                    "schema": if three_d { "3d" } else { "2d" },
                    "did_you_mean": did_you_mean,
                    "valid_components": all_names,
                    "hint": hint,
                }),
                verbose,
            );
        } else {
            eprintln!("error [UNKNOWN_COMPONENT]: {msg} ({hint})");
        }
        return Err(CliError::validation(msg).reported_if(json_output));
    };

    let report = describe_definition(comp_name, def, three_d);
    if json_output {
        print_json_with(&report, verbose);
    } else {
        print_text(&report);
    }
    Ok(0)
}

fn describe_definition(name: &str, def: &Value, three_d: bool) -> Value {
    let schema_label = if three_d { "3d" } else { "2d" };
    if let Some(variants) = def.get("enum").and_then(Value::as_array) {
        return json!({
            "ok": true,
            "command": "schema",
            "schema": schema_label,
            "component": name,
            "kind": "enum",
            "description": def.get("description").cloned().unwrap_or(Value::Null),
            "variants": variants,
            "fields": [],
            "required": [],
        });
    }
    let mut required: Vec<&str> = def
        .get("required")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    required.sort_unstable();

    let mut fields: Vec<Value> = def
        .get("properties")
        .and_then(Value::as_object)
        .map(|props| {
            let mut items: Vec<(&str, &Value)> =
                props.iter().map(|(k, v)| (k.as_str(), v)).collect();
            items.sort_by_key(|(k, _)| *k);
            items
                .into_iter()
                .map(|(fname, spec)| {
                    json!({
                        "name": fname,
                        "type": field_type(spec),
                        "required": required.contains(&fname),
                        "default": spec.get("default").cloned().unwrap_or(Value::Null),
                        "enum": spec.get("enum").cloned().unwrap_or(Value::Null),
                        "description": spec.get("description").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    fields.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .cmp(b["name"].as_str().unwrap_or(""))
    });

    json!({
        "ok": true,
        "command": "schema",
        "schema": schema_label,
        "component": name,
        "kind": if def.get("oneOf").is_some() || def.get("anyOf").is_some() { "union" } else { "struct" },
        "description": def.get("description").cloned().unwrap_or(Value::Null),
        "required": required,
        "fields": fields,
        "variants": def.get("oneOf").or_else(|| def.get("anyOf")).cloned().unwrap_or_else(|| json!([])),
    })
}

fn field_type(spec: &Value) -> String {
    if let Some(r) = spec.get("$ref").and_then(Value::as_str) {
        return r.rsplit('/').next().unwrap_or("unknown").to_owned();
    }
    if let Some(t) = spec.get("type").and_then(Value::as_str) {
        return if t == "array" {
            format!(
                "[{}]",
                field_type(spec.get("items").unwrap_or(&Value::Null))
            )
        } else {
            t.to_owned()
        };
    }
    if let Some(arr) = spec.get("type").and_then(Value::as_array) {
        return arr
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("|");
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(branches) = spec.get(key).and_then(Value::as_array) {
            return branches
                .iter()
                .map(field_type)
                .collect::<Vec<_>>()
                .join("|");
        }
    }
    if spec.get("const").is_some() {
        return "const".to_owned();
    }
    if spec.get("enum").is_some() {
        return "enum".to_owned();
    }
    "any".to_owned()
}

fn print_text(report: &Value) {
    let name = report["component"].as_str().unwrap_or("");
    let kind = report["kind"].as_str().unwrap_or("struct");
    let schema = report["schema"].as_str().unwrap_or("2d");
    println!("{name} ({schema} {kind})");
    if kind == "enum" {
        if let Some(vars) = report["variants"].as_array() {
            let joined: Vec<String> = vars
                .iter()
                .map(|v| v.as_str().unwrap_or("").to_owned())
                .collect();
            println!("  variants: {}", joined.join(", "));
        }
        return;
    }
    if let Some(fields) = report["fields"].as_array() {
        for f in fields {
            let req = if f["required"] == true {
                "required"
            } else {
                "optional"
            };
            println!(
                "  {}: {} ({req})",
                f["name"].as_str().unwrap_or(""),
                f["type"].as_str().unwrap_or("any")
            );
        }
    }
}
