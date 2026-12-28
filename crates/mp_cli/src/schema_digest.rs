//! `mp schema digest`: a compact field reference for Scene v1.
//!
//! The generated `schemas/scene.schema.json` is ~31 KB. Agents that only need
//! "which components exist and what fields do they take" should never page that
//! in, so this command renders the same generator output as a one-line-per-
//! component reference: at most 2 KB of text, or the same data as compact JSON.

use serde_json::Value;

mod render;

pub use render::{check_digest_ceiling, render_json, render_text};

/// Hard ceiling for the rendered text form.
pub const MAX_DIGEST_BYTES: usize = 2048;
/// Hard ceiling for the opt-in `Scene3d` (`--3d`) rendered text form.
pub const MAX_DIGEST_3D_BYTES: usize = 1024;

/// One component (or enum) from the scene schema.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentDigest {
    /// Definition name, e.g. `Transform`.
    pub name: String,
    /// Fields in name order (deterministic across runs and hosts).
    pub fields: Vec<FieldDigest>,
    /// Enum variants, empty for structs.
    pub variants: Vec<String>,
}

/// One field of a component.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldDigest {
    pub name: String,
    /// Compact type token, e.g. `f`, `s`, `[f]`, `SpriteRenderer`.
    pub ty: String,
    /// Whether the field may be omitted.
    pub optional: bool,
}

/// Compact reference derived from the scene schema.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Digest {
    pub scene_version: u64,
    pub components: Vec<ComponentDigest>,
}

/// Build a digest from a generated JSON schema.
pub fn digest(schema: &Value) -> Digest {
    let definitions = schema
        .get("definitions")
        .or_else(|| schema.get("$defs"))
        .and_then(Value::as_object);
    let Some(definitions) = definitions else {
        return Digest::default();
    };
    let required_of = |definition: &Value| -> Vec<String> {
        definition
            .get("required")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };

    let mut components = Vec::new();
    for (name, definition) in definitions {
        if let Some(variants) = definition.get("enum").and_then(Value::as_array) {
            let variants = variants
                .iter()
                .map(|value| match value {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>();
            components.push(ComponentDigest {
                name: name.clone(),
                fields: Vec::new(),
                variants,
            });
            continue;
        }
        let Some(properties) = definition.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let required = required_of(definition);
        let fields = properties
            .iter()
            .map(|(field, spec)| FieldDigest {
                name: field.clone(),
                ty: type_token(spec),
                optional: !required.iter().any(|item| item == field),
            })
            .collect();
        components.push(ComponentDigest {
            name: name.clone(),
            fields,
            variants: Vec::new(),
        });
    }
    components.sort_by(|a, b| a.name.cmp(&b.name));

    Digest {
        scene_version: scene_version(schema),
        components,
    }
}

/// `version` constant declared by `Scene`, defaulting to `1`.
fn scene_version(schema: &Value) -> u64 {
    let definitions = schema
        .get("definitions")
        .or_else(|| schema.get("$defs"))
        .and_then(Value::as_object);
    definitions
        .and_then(|definitions| definitions.get("Scene"))
        .and_then(|scene| scene.get("properties"))
        .and_then(|properties| properties.get("version"))
        .and_then(|version| {
            version
                .get("const")
                .or_else(|| version.get("default"))
                .and_then(Value::as_u64)
        })
        .unwrap_or(1)
}

/// One compact type token.
fn type_token(spec: &Value) -> String {
    if let Some(reference) = spec.get("$ref").and_then(Value::as_str) {
        return reference.rsplit('/').next().unwrap_or("unknown").to_owned();
    }
    if let Some(kind) = spec.get("type").and_then(Value::as_str) {
        return match kind {
            "number" => "f".to_owned(),
            "integer" => "i".to_owned(),
            "string" => "s".to_owned(),
            "boolean" => "b".to_owned(),
            "array" => format!(
                "[{}]",
                type_token(spec.get("items").unwrap_or(&Value::Null))
            ),
            "object" => "{..}".to_owned(),
            "null" => "null".to_owned(),
            other => other.to_owned(),
        };
    }
    // A fixed-value field (`Scene::version`) declares no `type` at all.
    if let Some(constant) = spec.get("const") {
        return match constant {
            Value::Bool(_) => "b".to_owned(),
            Value::Number(_) => "i".to_owned(),
            Value::String(_) => "s".to_owned(),
            Value::Null => "null".to_owned(),
            other => type_token(other),
        };
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(branches) = spec.get(key).and_then(Value::as_array) {
            let joined = branches
                .iter()
                .map(type_token)
                .collect::<Vec<_>>()
                .join("|");
            return joined;
        }
    }
    if spec.get("enum").is_some() {
        return "e".to_owned();
    }
    "?".to_owned()
}

/// Fixture schema shared by the model and renderer tests.
#[cfg(test)]
pub(crate) mod test_schema {
    use serde_json::{Value, json};

    /// Two structs, one enum and one array field.
    pub fn sample() -> Value {
        json!({
            "definitions": {
                "Scene": {
                    "type": "object",
                    "properties": {
                        "version": { "const": 1 },
                        "name": { "type": "string" },
                        "camera": { "$ref": "#/definitions/Camera2D" }
                    },
                    "required": ["version", "name"]
                },
                "Camera2D": {
                    "type": "object",
                    "properties": {
                        "x": { "type": "number" },
                        "zoom": { "type": "number" }
                    },
                    "required": ["x", "zoom"]
                },
                "ShapeKind": { "enum": ["circle", "box"] },
                "Rows": { "type": "object", "properties": { "v": { "type": "array", "items": { "type": "number" } } } }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::test_schema::sample;
    use super::*;

    #[test]
    fn digest_reports_components_sorted_with_compact_types() {
        let digest = digest(&sample());
        let names: Vec<&str> = digest.components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Camera2D", "Rows", "Scene", "ShapeKind"]);
        let scene = digest
            .components
            .iter()
            .find(|c| c.name == "Scene")
            .unwrap();
        let version = scene.fields.iter().find(|f| f.name == "version").unwrap();
        assert!(!version.optional, "version is a required const");
        assert_eq!(version.ty, "i", "a const number is an integer token");
        let camera = scene.fields.iter().find(|f| f.name == "camera").unwrap();
        assert!(camera.optional);
        assert_eq!(camera.ty, "Camera2D");
        let rows = digest.components.iter().find(|c| c.name == "Rows").unwrap();
        assert_eq!(rows.fields[0].ty, "[f]");
    }

    #[test]
    fn enums_render_as_variants() {
        let digest = digest(&sample());
        let kind = digest
            .components
            .iter()
            .find(|c| c.name == "ShapeKind")
            .unwrap();
        assert_eq!(kind.variants, vec!["circle", "box"]);
    }

    #[test]
    fn missing_definitions_yield_an_empty_digest() {
        assert_eq!(digest(&Value::Null), Digest::default());
        assert_eq!(digest(&serde_json::json!({})), Digest::default());
    }
}
