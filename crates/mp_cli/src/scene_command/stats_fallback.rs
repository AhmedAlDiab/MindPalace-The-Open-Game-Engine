//! Legacy untyped JSON fallback walker for `mp scene stats`.

use std::collections::BTreeSet;
use std::path::{Component, Path};

use serde_json::Value;

use super::StatsAccum;

pub(super) fn collect_fallback_value(doc: &Value, acc: &mut StatsAccum) {
    for key in ["root_entities", "entities"] {
        if let Some(entities) = doc.get(key).and_then(Value::as_array) {
            for entity in entities {
                walk_entity(entity, acc);
            }
        }
    }
    if let Some(ui) = doc.get("ui") {
        walk_ui_value(ui, acc);
    }
    if let Some(assets) = doc.get("assets") {
        collect_asset_strings(assets, &mut acc.asset_refs);
    }
}

fn walk_entity(entity: &Value, acc: &mut StatsAccum) {
    acc.entity_count += 1;
    if let Some(map) = entity.get("components").and_then(Value::as_object) {
        for (name, val) in map {
            *acc.components.entry(name.clone()).or_insert(0) += 1;
            collect_asset_strings(val, &mut acc.asset_refs);
        }
    }
    if let Some(children) = entity.get("children").and_then(Value::as_array) {
        for child in children {
            walk_entity(child, acc);
        }
    }
}

fn walk_ui_value(value: &Value, acc: &mut StatsAccum) {
    match value {
        Value::Object(map) => {
            if map.contains_key("kind") || map.contains_key("type") || map.contains_key("widget") {
                acc.ui_widget_count += 1;
            }
            if map.contains_key("text") || map.contains_key("label") {
                acc.ui_text_count += 1;
            }
            for (k, v) in map {
                if is_asset_key(k)
                    && let Some(s) = v.as_str()
                {
                    insert_asset_ref(s, &mut acc.asset_refs);
                } else {
                    walk_ui_value(v, acc);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                walk_ui_value(item, acc);
            }
        }
        _ => {}
    }
}

fn collect_asset_strings(value: &Value, asset_refs: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if is_asset_key(k)
                    && let Some(s) = v.as_str()
                {
                    insert_asset_ref(s, asset_refs);
                } else {
                    collect_asset_strings(v, asset_refs);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_asset_strings(item, asset_refs);
            }
        }
        _ => {}
    }
}

fn is_asset_key(key: &str) -> bool {
    matches!(
        key,
        "texture"
            | "atlas"
            | "font"
            | "mesh"
            | "audio"
            | "clip"
            | "music"
            | "sfx"
            | "script"
            | "shader"
            | "path"
            | "sprite"
    )
}

pub(super) fn insert_asset_ref(raw: &str, asset_refs: &mut BTreeSet<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    let normalized = to_forward_slash(trimmed);
    if !normalized.is_empty() {
        asset_refs.insert(normalized);
    }
}

fn to_forward_slash(raw: &str) -> String {
    let path = Path::new(raw);
    let mut parts = Vec::new();
    for c in path.components() {
        match c {
            Component::Normal(s) => {
                if let Some(t) = s.to_str() {
                    parts.push(t);
                }
            }
            Component::ParentDir => parts.push(".."),
            Component::CurDir => {}
            _ => return raw.replace('\\', "/"),
        }
    }
    parts.join("/")
}
