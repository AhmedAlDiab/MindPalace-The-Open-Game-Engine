//! Lean, cache-stable 8-tool MCP schema definitions (`<= 8,192 B`).

use serde_json::{Value, json};

/// Sorted names of the 8 domain tools exposed by `mp mcp`.
pub(crate) fn tool_names() -> Vec<&'static str> {
    vec![
        "mp_check",
        "mp_perceive",
        "mp_playtest",
        "mp_scene_patch",
        "mp_schema",
        "mp_sim",
        "mp_snap",
        "mp_validate",
    ]
}

/// Deterministic JSON array of MCP tool definitions.
pub(crate) fn tool_definitions() -> Value {
    json!([
        {
            "name": "mp_check",
            "description": "Run Rust, script, validate, sim, snap, matrix, and budget checks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "ticks": { "type": "integer" },
                    "skip_snap": { "type": "boolean" }
                }
            }
        },
        {
            "name": "mp_perceive",
            "description": "Emit a compact semantic scene graph (entities, relations, affordances, UI).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "tick": { "type": "integer" },
                    "seed": { "type": "integer" },
                    "input": { "type": "string" }
                }
            }
        },
        {
            "name": "mp_playtest",
            "description": "Run the deterministic playtest oracle (won|lost|stuck|running).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "input": { "type": "string" },
                    "ticks": { "type": "integer" },
                    "from": { "type": "string" },
                    "stuck_window": { "type": "integer" },
                    "out": { "type": "string" }
                }
            }
        },
        {
            "name": "mp_scene_patch",
            "description": "Apply a validated atomic RFC 6902 JSON patch to a scene.",
            "inputSchema": {
                "type": "object",
                "required": ["path", "patch"],
                "properties": {
                    "path": { "type": "string" },
                    "patch": { "type": "array" },
                    "expect_rev": { "type": "string" },
                    "dry_run": { "type": "boolean" }
                }
            }
        },
        {
            "name": "mp_schema",
            "description": "Print Scene v1/Scene3d digest or inspect one component.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "component": { "type": "string" },
                    "three_d": { "type": "boolean" }
                }
            }
        },
        {
            "name": "mp_sim",
            "description": "Run the deterministic 60 Hz simulation and emit state_hash.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "ticks": { "type": "integer" },
                    "seed": { "type": "integer" },
                    "input": { "type": "string" },
                    "metrics": { "type": "string", "enum": ["json", "jsonl", "csv"] }
                }
            }
        },
        {
            "name": "mp_snap",
            "description": "Render an offscreen PNG or run matrix/query/ASCII/DOM UI audits.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "scene": { "type": "string" },
                    "tick": { "type": "integer" },
                    "out": { "type": "string" },
                    "matrix": { "type": "boolean" },
                    "query": { "type": "string" },
                    "ascii": { "type": "boolean" },
                    "dom": { "type": "boolean" }
                }
            }
        },
        {
            "name": "mp_validate",
            "description": "Strictly validate a scene, manifest, assets, or input script.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                }
            }
        }
    ])
}
