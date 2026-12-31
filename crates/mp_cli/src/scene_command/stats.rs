//! `mp scene stats`: deterministic entity, component, UI, and asset-ref auditor.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mp_schema::{Scene, WidgetDef};
use serde_json::{Value, json};

use crate::{CliError, EXIT_ASSET, EXIT_DIVERGENCE, print_json_with};

#[path = "stats_fallback.rs"]
mod fallback;
use fallback::{collect_fallback_value, insert_asset_ref};

/// Maximum JSON stdout size enforced for `mp scene stats --json`.
pub const MAX_SCENE_STATS_JSON_BYTES: usize = 8_192;

/// Engine entity capacity limit reported in `mp scene stats`.
pub const ENTITY_LIMIT: usize = 100_000;

/// Engine UI widget capacity limit reported in `mp scene stats`.
pub const UI_WIDGET_LIMIT: usize = mp_schema::MAX_UI_WIDGETS;

/// Engine UI text element capacity limit reported in `mp scene stats`.
pub const UI_TEXT_LIMIT: usize = mp_schema::MAX_UI_TEXTS;

#[derive(Default)]
struct StatsAccum {
    entity_count: usize,
    components: BTreeMap<String, usize>,
    ui_widget_count: usize,
    ui_text_count: usize,
    asset_refs: BTreeSet<String>,
}

/// Run `mp scene stats` on a scene file or project directory.
pub(crate) fn run_stats(
    path: &Path,
    strict_assets: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let scene_path = crate::project::resolve_scene(path)?;
    let scene_dir = scene_path.parent().unwrap_or_else(|| Path::new("."));
    let root = mp_platform::assets::project_root(&scene_path);
    // `resolve_within` reads a relative base as root-relative; anchor the
    // scene's own folder absolutely so nested references stay beside it.
    let base = mp_platform::assets::absolute(scene_dir);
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

    let mut acc = StatsAccum::default();
    if let Ok(scene) = serde_json::from_str::<Scene>(&raw) {
        let expanded = match mp_schema::expand_prefab_instances(&scene) {
            Ok(items) => items,
            Err(err) => {
                return fail_asset(
                    json_output,
                    verbose,
                    format!("prefab expansion failed: {err}"),
                );
            }
        };
        collect_typed_scene(&scene, &expanded, &mut acc);
    } else {
        let doc: Value = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(err) => {
                return fail_asset(json_output, verbose, format!("invalid scene JSON: {err}"));
            }
        };
        collect_fallback_value(&doc, &mut acc);
    }

    let asset_list: Vec<String> = acc.asset_refs.into_iter().collect();
    let mut missing_assets = Vec::new();
    for asset in &asset_list {
        let valid = match mp_platform::assets::resolve_within(&root, &base, asset) {
            Ok(resolved) => root.join(resolved).is_file(),
            Err(_) => false,
        };
        if !valid {
            missing_assets.push(asset.clone());
        }
    }

    let failed_strict = strict_assets && !missing_assets.is_empty();
    let ok = !failed_strict;
    let mut payload = json!({
        "ok": ok,
        "entity_count": acc.entity_count,
        "entity_limit": ENTITY_LIMIT,
        "components": acc.components,
        "ui_widget_count": acc.ui_widget_count,
        "ui_widget_limit": UI_WIDGET_LIMIT,
        "ui_text_count": acc.ui_text_count,
        "ui_text_limit": UI_TEXT_LIMIT,
        "asset_refs": asset_list,
        "missing_assets": missing_assets,
    });
    if failed_strict {
        crate::failure_fields(
            &mut payload,
            EXIT_DIVERGENCE,
            "missing referenced scene assets",
        );
    }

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
            "scene stats: entities={}/{ENTITY_LIMIT} ui_widgets={}/{UI_WIDGET_LIMIT} ui_text={}/{UI_TEXT_LIMIT} assets={} missing={} ok={ok}",
            acc.entity_count,
            acc.ui_widget_count,
            acc.ui_text_count,
            asset_list.len(),
            missing_assets.len()
        );
    }
    Ok(if failed_strict { EXIT_DIVERGENCE } else { 0 })
}

fn collect_typed_scene(scene: &Scene, expanded: &[mp_schema::EntityDef], acc: &mut StatsAccum) {
    acc.entity_count = scene.root_entities.len() + expanded.len();
    for entity in scene.root_entities.iter().chain(expanded.iter()) {
        let c = &entity.components;
        macro_rules! count {
            ($field:expr, $name:literal) => {
                if $field.is_some() {
                    *acc.components.entry($name.to_owned()).or_insert(0) += 1;
                }
            };
        }
        count!(c.parent, "Parent");
        count!(c.transform, "Transform");
        count!(c.camera_2d, "Camera2D");
        count!(c.shape_sdf, "ShapeSdf");
        count!(c.sprite_renderer, "SpriteRenderer");
        count!(c.nine_slice, "NineSlice");
        count!(c.text_msdf, "TextMsdf");
        count!(c.screen_space, "ScreenSpace");
        count!(c.collider, "Collider2d");
        count!(c.tilemap, "Tilemap");
        count!(c.material_2d, "Material2d");
        count!(c.visible, "Visible");
        if let Some(s) = &c.sprite_renderer {
            insert_asset_ref(&s.atlas, &mut acc.asset_refs);
        }
        if let Some(n) = &c.nine_slice {
            insert_asset_ref(&n.atlas, &mut acc.asset_refs);
        }
        if let Some(t) = &c.text_msdf {
            insert_asset_ref(&t.font, &mut acc.asset_refs);
        }
        if let Some(a) = c.tilemap.as_ref().and_then(|t| t.atlas.as_deref()) {
            insert_asset_ref(a, &mut acc.asset_refs);
        }
        if let Some(m) = &c.material_2d {
            insert_asset_ref(&m.shader, &mut acc.asset_refs);
        }
    }
    for fb in &scene.flipbooks {
        insert_asset_ref(&fb.atlas, &mut acc.asset_refs);
    }
    if let Some(ui) = &scene.ui {
        walk_typed_ui(&ui.root, acc);
    }
}

fn walk_typed_ui(def: &WidgetDef, acc: &mut StatsAccum) {
    let children: &[WidgetDef] = match def {
        WidgetDef::Text(_) => {
            acc.ui_text_count += 1;
            &[]
        }
        WidgetDef::Stack(s) => {
            if s.fill.is_some() {
                acc.ui_widget_count += 1;
            }
            &s.children
        }
        WidgetDef::GridLayout(g) => {
            if g.fill.is_some() {
                acc.ui_widget_count += 1;
            }
            &g.children
        }
        WidgetDef::Scroll(s) => {
            acc.ui_widget_count += 1;
            &s.children
        }
        WidgetDef::Modal(m) => {
            acc.ui_widget_count += 1;
            &m.children
        }
        WidgetDef::Image(img) => {
            acc.ui_widget_count += 1;
            if let Some(atlas) = img.atlas.as_deref() {
                insert_asset_ref(atlas, &mut acc.asset_refs);
            }
            &[]
        }
        WidgetDef::Button(_)
        | WidgetDef::Toggle(_)
        | WidgetDef::Slider(_)
        | WidgetDef::ProgressBar(_)
        | WidgetDef::Gauge(_)
        | WidgetDef::Badge(_)
        | WidgetDef::RadialDial(_) => {
            acc.ui_widget_count += 1;
            &[]
        }
    };
    for child in children {
        walk_typed_ui(child, acc);
    }
}

fn fail_asset(json_output: bool, verbose: bool, msg: impl Into<String>) -> Result<u8, CliError> {
    let message = msg.into();
    if json_output {
        print_json_with(
            &json!({ "ok": false, "exit_code": EXIT_ASSET, "error": message }),
            verbose,
        );
        Ok(EXIT_ASSET)
    } else {
        Err(CliError::asset(message))
    }
}
