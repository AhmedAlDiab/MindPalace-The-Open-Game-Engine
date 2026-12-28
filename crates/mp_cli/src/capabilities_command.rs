//! `mp capabilities`: KV-cache-stable manifest of CLI commands, limits, digests, and codes.

use serde_json::{Value, json};

use crate::command_catalog::COMMAND_CATALOG;
use crate::{CliError, agent_pack, schema_digest, validate_hints};

const PACK_TOTAL_MAX_BYTES: usize = 22_528;
const REFERENCES_TOTAL_MAX_BYTES: usize = 20_480;
const REFERENCE_MAX_BYTES: usize = 6_144;
const SKILL_MD_MAX_BYTES: usize = 1_024;
const ROOT_AGENTS_MAX_BYTES: usize = 1_024;
const UI_SUMMARY_MAX_BYTES: usize = 2_048;

pub(crate) fn run(json_output: bool, verbose: bool) -> Result<u8, CliError> {
    let manifest = build_manifest();
    if json_output {
        crate::print_json_with(&manifest, verbose);
    } else {
        println!(
            "mp {} (scene v{}, skill pack v{} {})",
            manifest["cli_version"].as_str().unwrap_or(""),
            manifest["schema_version"].as_u64().unwrap_or(1),
            manifest["skill_pack"]["version"].as_u64().unwrap_or(0),
            manifest["skill_pack"]["api_digest"].as_str().unwrap_or("")
        );
        println!(
            "schemas: 2d {} B / {} B, 3d {} B / {} B",
            manifest["schema_digest"]["bytes"].as_u64().unwrap_or(0),
            manifest["schema_digest"]["max_bytes"].as_u64().unwrap_or(0),
            manifest["schema_3d_digest"]["bytes"].as_u64().unwrap_or(0),
            manifest["schema_3d_digest"]["max_bytes"]
                .as_u64()
                .unwrap_or(0)
        );
        println!(
            "commands: {} (use `mp capabilities --json` for full manifest)",
            COMMAND_CATALOG.len()
        );
    }
    Ok(0)
}

fn digest_summary(schema: &Value, max_bytes: usize) -> Value {
    let text = schema_digest::render_text(&schema_digest::digest(schema));
    json!({
        "bytes": text.len(),
        "fnv1a": agent_pack::fingerprint_bytes(text.as_bytes()),
        "max_bytes": max_bytes,
    })
}

pub(crate) fn build_manifest() -> Value {
    let schema_2d = mp_tools::scene_schema_value();
    let schema_3d = mp_tools::scene3d_schema_value();
    let commands: Vec<Value> = COMMAND_CATALOG
        .iter()
        .map(|meta| {
            json!({
                "args": meta.args,
                "exit_codes": meta.exit_codes,
                "name": meta.name,
                "purpose": meta.purpose,
                "reference": meta.reference,
            })
        })
        .collect();

    let components = schema_components(&schema_2d);
    let widgets = schema_widgets(&schema_2d);
    let luau_verbs = parse_luau_verbs(mp_script::MP_API_DECLARATION);

    json!({
        "cli_version": env!("CARGO_PKG_VERSION"),
        "command": "capabilities",
        "commands": commands,
        "components": components,
        "error_codes": validate_hints::ERROR_CODES,
        "exit_codes": [
            { "code": 0, "meaning": "success" },
            { "code": 1, "meaning": "validation or usage error" },
            { "code": 2, "meaning": "missing or unreadable asset" },
            { "code": 3, "meaning": "simulation divergence" },
            { "code": 4, "meaning": "toolchain, GPU, or render failure" },
            { "code": 5, "meaning": "scene revision conflict" },
        ],
        "features": [
            { "kind": "builtin", "name": "deterministic_60hz" },
            { "kind": "builtin", "name": "material_2d_wgsl" },
            { "kind": "builtin", "name": "procedural_audio_synth" },
            { "kind": "builtin", "name": "scene_3d_mpm1" },
            { "kind": "builtin", "name": "tilemap_ascii" },
            { "kind": "builtin", "name": "zero_vision_snap_audits" },
            { "kind": "opt_in_crate", "name": "mp_mobile_kit" },
            { "kind": "opt_in_crate", "name": "mp_physics_2d" },
            { "kind": "opt_in_crate", "name": "mp_render_3d" },
            { "kind": "opt_in_crate", "name": "mp_script" },
            { "kind": "android_feature", "name": "admob" },
            { "kind": "android_feature", "name": "billing" },
            { "kind": "android_feature", "name": "levelplay" },
            { "kind": "android_feature", "name": "play_games" },
            { "kind": "android_feature", "name": "scripting" },
        ],
        "limits": {
            "json_budget_bytes": mp_runtime::json_budget::STDOUT_JSON_CAP_BYTES,
            "max_digest_3d_bytes": schema_digest::MAX_DIGEST_3D_BYTES,
            "max_digest_bytes": schema_digest::MAX_DIGEST_BYTES,
            "max_diagnostic_ticks": crate::diagnostic::MAX_DIAGNOSTIC_TICKS,
            "max_sim_ticks": mp_runtime::MAX_SIM_TICKS,
            "max_ui_label_bytes": mp_schema::MAX_UI_LABEL_BYTES,
            "max_ui_named_nodes": mp_schema::MAX_UI_NAMED_NODES,
            "max_ui_texts": mp_schema::MAX_UI_TEXTS,
            "max_ui_widgets": mp_schema::MAX_UI_WIDGETS,
            "pack_budget_bytes": PACK_TOTAL_MAX_BYTES,
            "playable_max_bytes": crate::web_build::PLAYABLE_DEFAULT_MAX_BYTES,
            "reference_max_bytes": REFERENCE_MAX_BYTES,
            "references_max_bytes": REFERENCES_TOTAL_MAX_BYTES,
            "root_agents_max_bytes": ROOT_AGENTS_MAX_BYTES,
            "skill_md_max_bytes": SKILL_MD_MAX_BYTES,
            "ui_summary_max_bytes": UI_SUMMARY_MAX_BYTES,
        },
        "luau_verbs": luau_verbs,
        "mcp_tools": crate::mcp_command::tool_names(),
        "ok": true,
        "schema_3d_digest": digest_summary(&schema_3d, schema_digest::MAX_DIGEST_3D_BYTES),
        "schema_digest": digest_summary(&schema_2d, schema_digest::MAX_DIGEST_BYTES),
        "schema_version": mp_schema::SCENE_VERSION,
        "skill_pack": {
            "api_digest": agent_pack::api_digest(),
            "version": agent_pack::SKILL_PACK_VERSION,
        },
        "widgets": widgets,
    })
}

fn schema_components(schema: &Value) -> Vec<String> {
    let defs = schema.get("definitions").or_else(|| schema.get("$defs"));
    let mut names: Vec<String> = defs
        .and_then(|d| d.get("Components"))
        .and_then(|c| c.get("properties"))
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    names.sort_unstable();
    names
}

fn schema_widgets(schema: &Value) -> Vec<String> {
    let defs = schema.get("definitions").or_else(|| schema.get("$defs"));
    let mut names = Vec::new();
    let Some(widget_def) = defs.and_then(|d| d.get("WidgetDef")) else {
        return names;
    };
    let branches = widget_def
        .get("oneOf")
        .or_else(|| widget_def.get("anyOf"))
        .and_then(Value::as_array);
    if let Some(branches) = branches {
        for branch in branches {
            let ty = branch
                .get("properties")
                .and_then(|p| p.get("type"))
                .and_then(|t| {
                    t.get("const").and_then(Value::as_str).or_else(|| {
                        t.get("enum")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                    })
                });
            if let Some(ty) = ty {
                names.push(ty.to_owned());
            }
        }
    }
    names.sort_unstable();
    names.dedup();
    names
}

fn parse_luau_verbs(decl: &str) -> Vec<String> {
    let mut verbs = Vec::new();
    for line in decl.lines() {
        let trimmed = line.trim();
        if let Some((name, _rest)) = trimmed.split_once(':')
            && !name.is_empty()
            && !name.starts_with("local ")
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            verbs.push(name.to_owned());
        }
    }
    verbs.sort_unstable();
    verbs.dedup();
    verbs
}
