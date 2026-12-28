//! `mp scene stats`: deterministic entity, component, UI, and asset-ref auditor.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use serde_json::{Value, json};

use crate::{CliError, EXIT_ASSET, EXIT_DIVERGENCE, print_json_with};

/// Maximum JSON stdout size enforced for `mp scene stats --json`.
pub const MAX_SCENE_STATS_JSON_BYTES: usize = 8_192;

/// Engine entity capacity limit reported in `mp scene stats`.
pub const ENTITY_LIMIT: usize = 100_000;

/// Engine UI widget capacity limit reported in `mp scene stats`.
pub const UI_WIDGET_LIMIT: usize = 256;

/// Engine UI text element capacity limit reported in `mp scene stats`.
pub const UI_TEXT_LIMIT: usize = 128;

/// Run `mp scene stats` on a scene file or project directory.
pub(crate) fn run_stats(
    path: &Path,
    strict_assets: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let scene_path = crate::project::resolve_scene(path)?;
    let scene_dir = scene_path.parent().unwrap_or_else(|| Path::new("."));
    let root = mp_platform::assets::find_project_root(scene_dir)
        .unwrap_or_else(|| scene_dir.to_path_buf());
    let raw = match std::fs::read_to_string(&scene_path) {
        Ok(s) => s,
        Err(err) => {
            return fail_asset(
                json_output,
                verbose,
                format!("could not read scene {}: {err}", scene_path.display()),
            );
        }
    };
    let doc: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(err) => {
            return fail_asset(json_output, verbose, format!("invalid scene JSON: {err}"));
        }
    };

    let mut entity_count = 0usize;
    let mut components: BTreeMap<String, usize> = BTreeMap::new();
    let mut ui_widget_count = 0usize;
    let mut ui_text_count = 0usize;
    let mut asset_refs: BTreeSet<String> = BTreeSet::new();

    if let Some(entities) = doc.get("root_entities").and_then(Value::as_array) {
        for entity in entities {
            walk_entity(entity, &mut entity_count, &mut components, &mut asset_refs);
        }
    }
    if let Some(entities) = doc.get("entities").and_then(Value::as_array) {
        for entity in entities {
            walk_entity(entity, &mut entity_count, &mut components, &mut asset_refs);
        }
    }
    if let Some(ui) = doc.get("ui") {
        walk_ui(
            ui,
            &mut ui_widget_count,
            &mut ui_text_count,
            &mut asset_refs,
        );
    }
    if let Some(assets) = doc.get("assets") {
        collect_asset_strings(assets, &mut asset_refs);
    }

    let asset_list: Vec<String> = asset_refs.into_iter().collect();
    let mut missing_assets = Vec::new();
    for asset in &asset_list {
        let valid = match mp_platform::assets::resolve_within(&root, &root, asset) {
            Ok(resolved) => root.join(resolved).is_file(),
            Err(_) => false,
        };
        if !valid {
            missing_assets.push(asset.clone());
        }
    }

    let failed_strict = strict_assets && !missing_assets.is_empty();
    let ok = !failed_strict;
    let payload = json!({
        "ok": ok,
        "entity_count": entity_count,
        "entity_limit": ENTITY_LIMIT,
        "components": components,
        "ui_widget_count": ui_widget_count,
        "ui_widget_limit": UI_WIDGET_LIMIT,
        "ui_text_count": ui_text_count,
        "ui_text_limit": UI_TEXT_LIMIT,
        "asset_refs": asset_list,
        "missing_assets": missing_assets,
    });

    if json_output {
        let encoded = serde_json::to_string(&payload).unwrap_or_default();
        if !verbose && encoded.len() > MAX_SCENE_STATS_JSON_BYTES {
            return fail_asset(
                json_output,
                verbose,
                "scene stats JSON exceeds 8192 byte ceiling",
            );
        }
        print_json_with(&payload, verbose);
    } else {
        println!(
            "scene stats: entities={entity_count}/{ENTITY_LIMIT} ui_widgets={ui_widget_count}/{UI_WIDGET_LIMIT} ui_text={ui_text_count}/{UI_TEXT_LIMIT} assets={} missing={} ok={ok}",
            asset_list.len(),
            missing_assets.len()
        );
    }

    if failed_strict {
        Ok(EXIT_DIVERGENCE)
    } else {
        Ok(0)
    }
}

fn walk_entity(
    entity: &Value,
    entity_count: &mut usize,
    components: &mut BTreeMap<String, usize>,
    asset_refs: &mut BTreeSet<String>,
) {
    *entity_count += 1;
    if let Some(map) = entity.get("components").and_then(Value::as_object) {
        for (name, val) in map {
            *components.entry(name.clone()).or_insert(0) += 1;
            collect_asset_strings(val, asset_refs);
        }
    }
    if let Some(children) = entity.get("children").and_then(Value::as_array) {
        for child in children {
            walk_entity(child, entity_count, components, asset_refs);
        }
    }
}

fn walk_ui(
    value: &Value,
    ui_widget_count: &mut usize,
    ui_text_count: &mut usize,
    asset_refs: &mut BTreeSet<String>,
) {
    match value {
        Value::Object(map) => {
            if map.contains_key("kind") || map.contains_key("type") || map.contains_key("widget") {
                *ui_widget_count += 1;
            }
            if map.contains_key("text") || map.contains_key("label") {
                *ui_text_count += 1;
            }
            for (k, v) in map {
                if is_asset_key(k)
                    && let Some(s) = v.as_str()
                {
                    insert_asset_ref(s, asset_refs);
                } else {
                    walk_ui(v, ui_widget_count, ui_text_count, asset_refs);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                walk_ui(item, ui_widget_count, ui_text_count, asset_refs);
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

fn insert_asset_ref(raw: &str, asset_refs: &mut BTreeSet<String>) {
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

fn fail_asset(json_output: bool, verbose: bool, msg: impl Into<String>) -> Result<u8, CliError> {
    let message = msg.into();
    if json_output {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_ASSET,
                "error": message,
            }),
            verbose,
        );
        Ok(EXIT_ASSET)
    } else {
        Err(CliError::asset(message))
    }
}
