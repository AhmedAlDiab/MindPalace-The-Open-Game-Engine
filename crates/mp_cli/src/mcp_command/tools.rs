//! Lean, cache-stable 13-tool MCP schema definitions (`<= 8,192 B`).

use serde_json::{Value, json};

/// Sorted names of the 13 domain tools exposed by `mp mcp`.
pub(crate) fn tool_names() -> Vec<&'static str> {
    vec![
        "mp_budget",
        "mp_check",
        "mp_diff",
        "mp_explain",
        "mp_graph",
        "mp_perceive",
        "mp_playtest",
        "mp_rewind",
        "mp_scene_patch",
        "mp_schema",
        "mp_sim",
        "mp_snap",
        "mp_validate",
    ]
}

/// Returns `true` if `name` is a mutating MCP tool (`readOnlyHint: false`).
pub(crate) fn is_mutating_tool(name: &str) -> bool {
    matches!(name, "mp_scene_patch" | "mp_playtest")
}

/// Deterministic JSON array of MCP tool definitions.
pub(crate) fn tool_definitions() -> Value {
    json!([
        {
            "name": "mp_budget",
            "description": "Audit project asset sizes against preset ceilings.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "preset": { "type": "string" },
                    "max_bytes": { "type": "integer" }
                }
            }
        },
        {
            "name": "mp_check",
            "description": "Run Rust, script, validate, sim, snap, matrix, and budget checks.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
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
            "name": "mp_diff",
            "description": "Compare two PNG images and report pixel diff stats.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["a", "b"],
                "properties": {
                    "a": { "type": "string" },
                    "b": { "type": "string" },
                    "out": { "type": "string" },
                    "threshold": { "type": "integer" },
                    "max_diff_pct": { "type": "number" }
                }
            }
        },
        {
            "name": "mp_explain",
            "description": "Explain an mp exit code or structured error code.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["code"],
                "properties": {
                    "code": { "type": "string" }
                }
            }
        },
        {
            "name": "mp_graph",
            "description": "Query the deterministic project knowledge graph.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["op"],
                "properties": {
                    "op": { "type": "string", "enum": ["find", "callers", "callees", "blast", "snippet"] },
                    "path": { "type": "string" },
                    "symbol": { "type": "string" },
                    "kind": { "type": "string" },
                    "direction": { "type": "string", "enum": ["reverse", "forward"] },
                    "depth": { "type": "integer" },
                    "limit": { "type": "integer" },
                    "max_bytes": { "type": "integer" },
                    "scope": { "type": "string", "enum": ["src", "all"] },
                    "exclude_tests": { "type": "boolean" },
                    "allow_stale": { "type": "boolean" }
                }
            }
        },
        {
            "name": "mp_perceive",
            "description": "Emit a compact semantic scene graph (entities, relations, affordances, UI).",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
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
            "annotations": { "readOnlyHint": false, "destructiveHint": false },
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
            "name": "mp_rewind",
            "description": "Scrub a deterministic tick window ending at --at with causal diffs.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "at": { "type": "integer" },
                    "window": { "type": "integer" },
                    "step": { "type": "integer" },
                    "seed": { "type": "integer" },
                    "input": { "type": "string" },
                    "watch": { "type": "string" }
                }
            }
        },
        {
            "name": "mp_scene_patch",
            "description": "Apply a validated atomic RFC 6902 JSON patch to a scene.",
            "annotations": { "readOnlyHint": false, "destructiveHint": false },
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
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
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
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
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
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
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
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                }
            }
        }
    ])
}
