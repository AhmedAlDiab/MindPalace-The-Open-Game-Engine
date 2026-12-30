//! `mp explain <code>`: single source-of-truth lookup for exit codes and error codes.

use serde_json::{Value, json};

use crate::{CliError, validate_hints};

const DOC_EXIT: &str = "docs/CLI_REFERENCE.md#exit-codes";
const DOC_ERROR: &str = "docs/CLI_REFERENCE.md#error-codes";

/// Structured explanation entry for one CLI exit code or machine-readable error code.
pub(crate) struct ExplainEntry {
    pub(crate) code: &'static str,
    pub(crate) kind: &'static str,
    pub(crate) exit_code: u8,
    pub(crate) cause: &'static str,
    pub(crate) fix: &'static str,
    pub(crate) doc_anchor: &'static str,
}

const EXIT_ENTRIES: &[ExplainEntry] = &[
    ExplainEntry {
        code: "0",
        kind: "exit_code",
        exit_code: 0,
        cause: "Command completed successfully.",
        fix: "No action required.",
        doc_anchor: DOC_EXIT,
    },
    ExplainEntry {
        code: "1",
        kind: "exit_code",
        exit_code: 1,
        cause: "Scene, schema, manifest, or CLI usage validation failed.",
        fix: "Inspect the validation error path/hint, fix the input, and re-run `mp validate`.",
        doc_anchor: DOC_EXIT,
    },
    ExplainEntry {
        code: "2",
        kind: "exit_code",
        exit_code: 2,
        cause: "A required asset, file, font, or lookup code was missing or unreadable.",
        fix: "Verify the path/code exists inside the project root and is readable.",
        doc_anchor: DOC_EXIT,
    },
    ExplainEntry {
        code: "3",
        kind: "exit_code",
        exit_code: 3,
        cause: "Deterministic simulation hash, state snapshot, or golden image diverged, or a verification, budget, bundle, or asset gate failed.",
        fix: "Inspect the diff or bisect report (`mp bisect` / `mp snap --diff`) before updating baselines.",
        doc_anchor: DOC_EXIT,
    },
    ExplainEntry {
        code: "4",
        kind: "exit_code",
        exit_code: 4,
        cause: "Toolchain, compiler, GPU, adapter, or external process failure.",
        fix: "Run `mp doctor --json` to diagnose missing tools or GPU issues.",
        doc_anchor: DOC_EXIT,
    },
    ExplainEntry {
        code: "5",
        kind: "exit_code",
        exit_code: 5,
        cause: "Scene revision conflict (`--expect-rev` mismatch) or read-only MCP policy violation.",
        fix: "Re-read the scene revision before patching, or restart `mp mcp` with `--mode open`.",
        doc_anchor: DOC_EXIT,
    },
];

const EXTRA_ERROR_ENTRIES: &[ExplainEntry] = &[
    ExplainEntry {
        code: "CONFLICTING_PROJECTION",
        kind: "error_code",
        exit_code: 1,
        cause: "A 3D camera entity declares conflicting projection settings (for example both perspective and orthographic fields).",
        fix: "Remove the conflicting projection field so the camera uses a single projection mode.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "DUPLICATE_NAME",
        kind: "error_code",
        exit_code: 1,
        cause: "Two entities share the same name in a scene.",
        fix: "Give each entity a unique name.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "DUPLICATE_WIDGET_NAME",
        kind: "error_code",
        exit_code: 1,
        cause: "Two UI widgets share the same name.",
        fix: "Give each UI widget a unique name.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "EMPTY_ID",
        kind: "error_code",
        exit_code: 1,
        cause: "An identifier string is empty.",
        fix: "Provide a non-empty identifier.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "EMPTY_LAYER",
        kind: "error_code",
        exit_code: 1,
        cause: "A tilemap layer name is empty.",
        fix: "Provide a non-empty layer name.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "EMPTY_PREFAB_NAME",
        kind: "error_code",
        exit_code: 1,
        cause: "A prefab definition has an empty name.",
        fix: "Provide a non-empty prefab name.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "EMPTY_WIDGET_NAME",
        kind: "error_code",
        exit_code: 1,
        cause: "A UI widget name is empty.",
        fix: "Provide a non-empty widget name.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "ID_RESERVED",
        kind: "error_code",
        exit_code: 1,
        cause: "An entity uses a reserved ID value (such as 0).",
        fix: "Use a positive non-reserved entity ID.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_CLIP",
        kind: "error_code",
        exit_code: 1,
        cause: "A clip configuration is invalid.",
        fix: "Ensure clip bounds and parameters are finite and positive.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_CLIP_RECT",
        kind: "error_code",
        exit_code: 1,
        cause: "A `clip_rect` has non-finite or non-positive dimensions.",
        fix: "Set valid `[x, y, w, h]` values with positive width and height.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_FOV",
        kind: "error_code",
        exit_code: 1,
        cause: "A 3D camera `fov_deg` is out of range or non-finite.",
        fix: "Set `fov_deg` to a finite angle strictly between 0 and 180 degrees.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_LIGHT",
        kind: "error_code",
        exit_code: 1,
        cause: "A 3D light component has invalid parameters.",
        fix: "Ensure light direction, color, intensity, and range are valid finite values.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_MATERIAL",
        kind: "error_code",
        exit_code: 1,
        cause: "A material definition has invalid parameters.",
        fix: "Inspect material color, roughness, metallic, or shader fields and fix out-of-range values.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_ORTHO",
        kind: "error_code",
        exit_code: 1,
        cause: "A 3D camera `ortho_size` is non-positive or non-finite.",
        fix: "Set `ortho_size` to a positive finite number.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_SHADOW",
        kind: "error_code",
        exit_code: 1,
        cause: "A shadow configuration has invalid parameters.",
        fix: "Ensure shadow bias, resolution, and distance values are valid.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_SPOT_CONE",
        kind: "error_code",
        exit_code: 1,
        cause: "A spot light cone angle configuration is invalid.",
        fix: "Ensure inner cone angle is non-negative and <= outer cone angle.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_VERSION",
        kind: "error_code",
        exit_code: 1,
        cause: "A document version field is invalid or unsupported.",
        fix: "Use the supported schema version.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_WIDGET_NAME",
        kind: "error_code",
        exit_code: 1,
        cause: "A UI widget name contains disallowed characters.",
        fix: "Use alphanumeric, underscore, or hyphen characters in widget names.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "MISSING_GLYPH",
        kind: "error_code",
        exit_code: 1,
        cause: "A TextMsdf entity or UI widget text/label uses a character not present in the resolved .msdf.json font atlas.",
        fix: "Re-bake the font with `mp bake font --charset ...` to include the missing glyph(s).",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "NON_POSITIVE_EXTENT",
        kind: "error_code",
        exit_code: 1,
        cause: "A shape or collider extent is zero or negative.",
        fix: "Set all extent components to positive finite numbers.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "NON_POSITIVE_RADIUS",
        kind: "error_code",
        exit_code: 1,
        cause: "A radius value is zero or negative.",
        fix: "Set the radius to a positive finite number.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "RESERVED_TILE_KEY",
        kind: "error_code",
        exit_code: 1,
        cause: "A tilemap legend defines a reserved tile key.",
        fix: "Choose a different legend character that is not reserved.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "TOO_MANY_FLIPBOOKS",
        kind: "error_code",
        exit_code: 1,
        cause: "A scene declares more flipbooks than the runtime cap (32).",
        fix: "Reduce `flipbooks` in the scene to at most 32 entries.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "TOO_MANY_LIGHTS",
        kind: "error_code",
        exit_code: 1,
        cause: "A 3D scene exceeds the maximum supported light count.",
        fix: "Reduce the number of lights in the scene.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "ZERO_VECTOR",
        kind: "error_code",
        exit_code: 1,
        cause: "A direction or axis vector has zero length.",
        fix: "Provide a non-zero finite vector.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "read_only_violation",
        kind: "error_code",
        exit_code: 5,
        cause: "A mutating MCP tool call was rejected by `--read-only`, `--mode strict`, or `--mode cautious`.",
        fix: "Use inspection tools, pass `dry_run: true` in cautious mode, or restart `mp mcp` with `--mode open`.",
        doc_anchor: "docs/CLI_REFERENCE.md#subcommands",
    },
    ExplainEntry {
        code: "GRAPH_STALE",
        kind: "error_code",
        exit_code: 1,
        cause: "The on-disk graph artifact is missing or out of date with project files.",
        fix: "Run `mp graph build` to refresh `.mp/graph/graph.json`, or pass `--allow-stale` to query anyway.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "GRAPH_INCOMPLETE",
        kind: "error_code",
        exit_code: 1,
        cause: "`mp graph build --strict` failed because one or more files produced graph diagnostics.",
        fix: "Inspect the reported `diagnostics` (for example invalid JSON or escaping references), fix them, and rebuild.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "GRAPH_DIVERGED",
        kind: "error_code",
        exit_code: 3,
        cause: "`mp graph build --check` detected that the on-disk graph digest differs from the current project.",
        fix: "Run `mp graph build` to update the artifact and re-check.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "GRAPH_DIGEST_MISMATCH",
        kind: "error_code",
        exit_code: 5,
        cause: "`mp graph build --expect-digest` did not match the computed graph digest.",
        fix: "Re-read the current digest via `mp graph status --json` or rebuild before retrying.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "GRAPH_UNKNOWN_OP",
        kind: "error_code",
        exit_code: 1,
        cause: "`mp graph query --op` received an unrecognized operation name.",
        fix: "Pass one of: `find`, `callers`, `callees`, `blast`, `snippet`.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "GRAPH_SYMBOL_NOT_FOUND",
        kind: "error_code",
        exit_code: 1,
        cause: "The requested symbol id or name did not match any node in the graph artifact.",
        fix: "Run `mp graph query --op find --symbol <text>` to locate valid node ids.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "GRAPH_PARSE_FAILED",
        kind: "error_code",
        exit_code: 1,
        cause: "A scene, manifest, or source file could not be parsed during graph extraction.",
        fix: "Run `mp validate` on the failing file and fix the syntax error, then run `mp graph build`.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "GRAPH_ARTIFACT_UNREADABLE",
        kind: "error_code",
        exit_code: 2,
        cause: "The graph artifact file could not be read, is corrupt JSON, or uses an unsupported schema version.",
        fix: "Remove or regenerate the artifact with `mp graph build`.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "ID_TOO_LARGE",
        kind: "error_code",
        exit_code: 1,
        cause: "An entity id exceeds `MAX_EXACT_SCRIPT_ID` (2^53 - 1).",
        fix: "Use a positive integer entity id <= 9007199254740991.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "FLAG_INJECTION",
        kind: "error_code",
        exit_code: 1,
        cause: "A positional argument began with `-` where a value was expected.",
        fix: "Prefix the argument with `--` or avoid leading `-` in filenames.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "PATH_ESCAPE",
        kind: "error_code",
        exit_code: 1,
        cause: "A path attempted to escape the project root directory.",
        fix: "Use a relative path confined within the project root.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "INVALID_HELLO",
        kind: "error_code",
        exit_code: 1,
        cause: "The MCP or tool protocol handshake message was malformed.",
        fix: "Send a valid initialize/hello envelope matching the documented schema.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "PROTOCOL_VERSION_MISMATCH",
        kind: "error_code",
        exit_code: 1,
        cause: "The client and server protocol versions do not match.",
        fix: "Upgrade the client or server so both speak the same protocol version.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "UNKNOWN_OP",
        kind: "error_code",
        exit_code: 1,
        cause: "An unrecognized operation name was passed to a command or tool.",
        fix: "Run `mp help` or `mp capabilities --json` to list supported operations.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "BUDGET_EXCEEDED",
        kind: "error_code",
        exit_code: 3,
        cause: "Project assets or payload exceeded the configured byte budget.",
        fix: "Inspect `largest_files` in `mp budget --json` and trim or compress assets.",
        doc_anchor: DOC_ERROR,
    },
    ExplainEntry {
        code: "UNKNOWN_EXPLAIN_CODE",
        kind: "error_code",
        exit_code: 2,
        cause: "The requested exit or error code is not in the `mp explain` catalog.",
        fix: "Pass an exit code `0`–`5` or a machine-readable error code emitted by `mp`.",
        doc_anchor: DOC_ERROR,
    },
];

/// Look up an exit code (`0`–`5`) or structured error code.
pub(crate) fn lookup(raw: &str) -> Option<ExplainEntry> {
    let code = raw.trim();
    if let Some(e) = EXIT_ENTRIES.iter().find(|e| e.code == code) {
        return Some(ExplainEntry { ..*e });
    }
    if let Some(e) = EXTRA_ERROR_ENTRIES.iter().find(|e| e.code == code) {
        return Some(ExplainEntry { ..*e });
    }
    if validate_hints::ERROR_CODES.contains(&code) {
        let (exit_code, cause, fix) = error_code_details(code);
        return Some(ExplainEntry {
            code: validate_hints::ERROR_CODES
                .iter()
                .copied()
                .find(|c| *c == code)
                .expect("contained"),
            kind: "error_code",
            exit_code,
            cause,
            fix,
            doc_anchor: DOC_ERROR,
        });
    }
    None
}

fn error_code_details(code: &str) -> (u8, &'static str, &'static str) {
    match code {
        "REV_MISMATCH" => (
            5,
            "The scene file revision changed since `--expect-rev` was read.",
            "Re-read the current `rev` via `mp map` or `mp validate`, then re-apply the edit.",
        ),
        "NO_UNDO_SNAPSHOT" | "CORRUPT_UNDO_SNAPSHOT" => (
            1,
            "The requested undo snapshot is absent or failed integrity validation.",
            "Ensure a prior mutation created an undo snapshot, or restore from `mp checkpoint`.",
        ),
        "MISSING_ASSET" | "MISSING_TILEMAP_ATLAS" | "UNREADABLE_ASSET" => (
            2,
            "A referenced asset path does not exist or cannot be read.",
            "Check the relative path under `assets/` and bake or copy the missing file.",
        ),
        "SHADER_GPU_CHECK_SKIPPED" => (
            0,
            "Optional GPU shader compilation check was skipped (no headless GPU adapter).",
            "Re-run on a host with a GPU adapter or software Vulkan driver to verify shader compilation.",
        ),
        "INVALID_PATCH_POINTER" => (
            1,
            "An RFC 6902 JSON Patch pointer did not resolve in the target scene document.",
            "Use the reported `nearest_valid_pointer` and `available_keys` to correct the pointer path.",
        ),
        "UNKNOWN_FIELD"
        | "UNKNOWN_INSTANCE_FIELD"
        | "UNKNOWN_COMPONENT"
        | "UNKNOWN_PREFAB"
        | "UNKNOWN_ACTION"
        | "UNKNOWN_TILE_CHAR" => (
            1,
            "A scene, prefab, component, tilemap, or replay references an unrecognized identifier.",
            "Check `mp schema <component> --json` or the `did_you_mean` suggestion and fix the name.",
        ),
        "MISSING_FIELD" | "MISSING_ENTITY" => (
            1,
            "A required field or referenced entity ID is missing.",
            "Add the missing field or point to an existing entity ID from `mp map`.",
        ),
        "INVALID_JSON" | "UNSUPPORTED_VERSION" => (
            1,
            "The document could not be parsed as JSON or declares an unsupported schema version.",
            "Fix JSON syntax and ensure `version` matches `mp capabilities --json`.",
        ),
        "TOO_MANY_ENTITIES"
        | "TOO_MANY_ERRORS"
        | "TOO_MANY_NAMED_NODES"
        | "TOO_MANY_TEXTS"
        | "TOO_MANY_UI_NODES"
        | "TOO_MANY_WARNINGS"
        | "TOO_MANY_WIDGETS"
        | "LABEL_TOO_LONG"
        | "SHADER_TOO_LARGE" => (
            1,
            "A fixed engine capacity or budget ceiling was exceeded.",
            "Reduce count or size below the limit reported in `mp capabilities --json`.",
        ),
        "PARENT_CYCLE"
        | "PARENT_DEPTH"
        | "PARENT_MISSING"
        | "PARENT_SELF"
        | "DUPLICATE_ID"
        | "DUPLICATE_CAMERA"
        | "DUPLICATE_INSTANCE_FIELD"
        | "DUPLICATE_INSTANCE_ROW" => (
            1,
            "A hierarchy, uniqueness, or instance table invariant was violated.",
            "Ensure unique IDs/cameras/fields and an acyclic parent tree within max depth 16.",
        ),
        _ => (
            1,
            "A scene, asset, or component field failed validation constraints.",
            "Run `mp validate --json` to inspect the failing field path and apply its `hint`.",
        ),
    }
}

pub(crate) fn run(code: &str, json_output: bool) -> Result<u8, CliError> {
    let Some(entry) = lookup(code) else {
        let msg = format!(
            "unknown exit or error code `{code}`; expected 0..=5 or a code from `mp capabilities --json`"
        );
        if json_output {
            crate::print_json(&json!({
                "ok": false,
                "command": "explain",
                "exit_code": crate::EXIT_ASSET,
                "error_code": "UNKNOWN_EXPLAIN_CODE",
                "error": msg,
            }));
            return Ok(crate::EXIT_ASSET);
        }
        return Err(CliError::asset(msg));
    };

    if json_output {
        let payload: Value = json!({
            "ok": true,
            "command": "explain",
            "code": entry.code,
            "kind": entry.kind,
            "exit_code": entry.exit_code,
            "cause": entry.cause,
            "fix": entry.fix,
            "doc_anchor": entry.doc_anchor,
        });
        crate::print_json(&payload);
    } else {
        println!(
            "{} ({}, exit {})\n  cause: {}\n  fix:   {}\n  docs:  {}",
            entry.code, entry.kind, entry.exit_code, entry.cause, entry.fix, entry.doc_anchor
        );
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_exit_code_and_error_code_has_an_explanation() {
        for exit in ["0", "1", "2", "3", "4", "5"] {
            let entry = lookup(exit).unwrap_or_else(|| panic!("missing exit code {exit}"));
            assert!(!entry.cause.is_empty());
            assert!(!entry.fix.is_empty());
            assert!(!entry.doc_anchor.is_empty());
        }
        for code in validate_hints::ERROR_CODES {
            let entry = lookup(code).unwrap_or_else(|| panic!("missing error code {code}"));
            assert!(!entry.cause.is_empty());
            assert!(!entry.fix.is_empty());
            assert!(!entry.doc_anchor.is_empty());
        }
        assert!(lookup("read_only_violation").is_some());
        for code in [
            "GRAPH_STALE",
            "GRAPH_INCOMPLETE",
            "GRAPH_DIVERGED",
            "GRAPH_DIGEST_MISMATCH",
            "GRAPH_UNKNOWN_OP",
            "GRAPH_SYMBOL_NOT_FOUND",
            "GRAPH_PARSE_FAILED",
            "GRAPH_ARTIFACT_UNREADABLE",
        ] {
            let entry = lookup(code).unwrap_or_else(|| panic!("missing graph code {code}"));
            assert!(!entry.cause.is_empty());
            assert!(!entry.fix.is_empty());
            assert!(!entry.doc_anchor.is_empty());
        }
        assert!(lookup("NOT_A_REAL_CODE").is_none());
    }
}
