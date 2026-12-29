//! `mp graph`: deterministic project knowledge graph index, status, and queries.

use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;

use crate::graph_command::artifact::{
    DEFAULT_CACHE_REL, build_graph, detect_staleness, load_artifact, resolve_out_path,
    write_artifact_and_cache,
};
use crate::graph_command::model::{emit_failure, normalize_digest};
use crate::graph_command::scan::{rel_slash, scan_project};
use crate::{CliError, EXIT_CONFLICT, EXIT_DIVERGENCE, EXIT_VALIDATION};

pub(crate) mod artifact;
pub(crate) mod data_extract;
pub(crate) mod luau_extract;
pub(crate) mod luau_extract_helpers;
pub(crate) mod model;
pub(crate) mod query;
pub(crate) mod query_ops;
pub(crate) mod resolve;
pub(crate) mod resolve_paths;
pub(crate) mod rust_extract;
pub(crate) mod rust_extract_helpers;
pub(crate) mod scan;
pub(crate) mod scene_extract;

const DEFAULT_NODE_CAP: usize = 12;
const DEFAULT_EDGE_CAP: usize = 8;
const DEFAULT_DIAG_CAP: usize = 4;
const DEFAULT_STALE_CAP: usize = 8;

/// Options for `mp graph build`.
pub(crate) struct GraphBuildOptions {
    pub(crate) path: PathBuf,
    pub(crate) out: Option<PathBuf>,
    pub(crate) check: bool,
    pub(crate) expect_digest: Option<String>,
    pub(crate) strict: bool,
    pub(crate) timings: bool,
    pub(crate) json: bool,
    pub(crate) verbose: bool,
}

/// Options for `mp graph status`.
pub(crate) struct GraphStatusOptions {
    pub(crate) path: PathBuf,
    pub(crate) out: Option<PathBuf>,
    pub(crate) json: bool,
    pub(crate) verbose: bool,
}

/// Execute `mp graph build`.
pub(crate) fn run_build(opts: GraphBuildOptions) -> Result<u8, CliError> {
    let t_start = Instant::now();
    let project = scan_project(&opts.path)?;
    let t_scan = Instant::now();
    let out_path = resolve_out_path(&project.root, opts.out.as_deref())?;
    let cache_path = project.root.join(DEFAULT_CACHE_REL);
    let built = build_graph(&project, &cache_path)?;
    let t_build = Instant::now();
    let art = &built.artifact;
    let rel_art = rel_slash(&project.root, &out_path);

    if opts.timings {
        eprintln!(
            "graph timings: scan={}ms build={}ms cache_hits={} cache_misses={} rust_parsed={}",
            t_scan.duration_since(t_start).as_millis(),
            t_build.duration_since(t_scan).as_millis(),
            built.cache_hits,
            built.cache_misses,
            built.rust_parsed
        );
    }

    if let Some(expected) = &opts.expect_digest {
        let norm_exp = normalize_digest(expected);
        if art.digest != norm_exp {
            emit_failure(
                opts.json,
                opts.verbose,
                "graph build",
                EXIT_CONFLICT,
                "GRAPH_DIGEST_MISMATCH",
                &format!("expected digest {norm_exp}, got {}", art.digest),
                Some(norm_exp),
                Some(art.digest.clone()),
            );
            return Ok(EXIT_CONFLICT);
        }
    }

    if opts.check {
        let on_disk = load_artifact(&out_path)?;
        let expected_digest = on_disk.as_ref().map(|a| a.digest.clone());
        if expected_digest.as_deref() != Some(art.digest.as_str()) {
            emit_failure(
                opts.json,
                opts.verbose,
                "graph build",
                EXIT_DIVERGENCE,
                "GRAPH_DIVERGED",
                "on-disk graph artifact differs from current project graph",
                expected_digest,
                Some(art.digest.clone()),
            );
            return Ok(EXIT_DIVERGENCE);
        }
    } else {
        write_artifact_and_cache(art, &out_path, &built.cache_json, &cache_path)?;
    }

    if opts.strict && !art.complete {
        emit_failure(
            opts.json,
            opts.verbose,
            "graph build",
            EXIT_VALIDATION,
            "GRAPH_INCOMPLETE",
            &format!(
                "graph build recorded {} diagnostic(s)",
                art.diagnostics.len()
            ),
            None,
            Some(art.digest.clone()),
        );
        return Ok(EXIT_VALIDATION);
    }

    let (mut node_cap, mut edge_cap, mut diag_cap) = if opts.verbose {
        (usize::MAX, usize::MAX, usize::MAX)
    } else {
        (DEFAULT_NODE_CAP, DEFAULT_EDGE_CAP, DEFAULT_DIAG_CAP)
    };
    let build_payload = |nc: usize, ec: usize, dc: usize| {
        let sn = art.nodes.len().min(nc);
        let se = art.edges.len().min(ec);
        let sd = art.diagnostics.len().min(dc);
        let nodes_j: Vec<serde_json::Value> = art
            .nodes
            .iter()
            .take(nc)
            .map(|n| {
                if opts.verbose {
                    json!(n)
                } else {
                    json!({ "id": n.id, "kind": n.kind })
                }
            })
            .collect();
        let edges_j: Vec<serde_json::Value> = art
            .edges
            .iter()
            .take(ec)
            .map(|e| {
                if opts.verbose {
                    json!(e)
                } else {
                    json!({ "kind": e.kind, "from": e.from, "to": e.to })
                }
            })
            .collect();
        json!({
            "ok": true, "command": "graph build", "graph_schema": art.graph_schema,
            "project": art.project, "artifact": rel_art, "digest": art.digest, "complete": art.complete,
            "counts": art.counts,
            "omitted": { "nodes": art.nodes.len() - sn, "edges": art.edges.len() - se, "diagnostics": art.diagnostics.len() - sd },
            "nodes": nodes_j, "edges": edges_j,
            "diagnostics": art.diagnostics.iter().take(dc).collect::<Vec<_>>(),
        })
    };
    if opts.json {
        if opts.verbose {
            crate::print_json_with(&build_payload(node_cap, edge_cap, diag_cap), true);
        } else {
            let mut line = serde_json::to_string(&build_payload(node_cap, edge_cap, diag_cap))
                .unwrap_or_else(|_| "{}".to_owned());
            while line.len() + 1 >= 2_048 && (edge_cap > 0 || node_cap > 0 || diag_cap > 0) {
                if edge_cap > 0 {
                    edge_cap -= 1;
                } else if node_cap > 0 {
                    node_cap -= 1;
                } else {
                    diag_cap -= 1;
                }
                line = serde_json::to_string(&build_payload(node_cap, edge_cap, diag_cap))
                    .unwrap_or_else(|_| "{}".to_owned());
            }
            println!("{line}");
        }
    } else {
        println!(
            "graph {} ({} nodes, {} edges, {} files, complete={})",
            art.digest, art.counts.nodes, art.counts.edges, art.counts.files, art.complete
        );
    }
    Ok(0)
}

/// Execute `mp graph status`.
pub(crate) fn run_status(opts: GraphStatusOptions) -> Result<u8, CliError> {
    let root = crate::graph_command::scan::resolve_project_root(&opts.path)?;
    let out_path = resolve_out_path(&root, opts.out.as_deref())?;
    let Some(art) = load_artifact(&out_path)? else {
        let payload = json!({
            "ok": true,
            "command": "graph status",
            "artifact": null,
            "digest": null,
            "stale": true,
            "stale_files": [],
            "counts": null,
            "by_kind": {},
            "unparsed": 0,
            "hint": "run mp graph build",
        });
        if opts.json {
            crate::print_json_with(&payload, opts.verbose);
        } else {
            println!("graph missing (run mp graph build)");
        }
        return Ok(0);
    };
    let stale_files = detect_staleness(&root, &art)?;
    let stale = !stale_files.is_empty();
    let mut cap = if opts.verbose {
        usize::MAX
    } else {
        DEFAULT_STALE_CAP
    };
    let hint = if stale {
        "run mp graph build"
    } else {
        "graph is up to date"
    };
    let rel_art = rel_slash(&root, &out_path);
    let status_payload = |c: usize| {
        let shown: Vec<&String> = stale_files.iter().take(c).collect();
        json!({
            "ok": true, "command": "graph status", "artifact": rel_art, "digest": art.digest,
            "stale": stale, "stale_files": shown,
            "counts": { "files": art.counts.files, "nodes": art.counts.nodes, "edges": art.counts.edges, "diagnostics": art.counts.diagnostics },
            "by_kind": art.counts.by_kind, "unparsed": art.counts.unparsed, "hint": hint,
        })
    };
    if opts.json {
        if opts.verbose {
            crate::print_json_with(&status_payload(cap), true);
        } else {
            let mut line =
                serde_json::to_string(&status_payload(cap)).unwrap_or_else(|_| "{}".to_owned());
            while line.len() + 1 >= 1_024 && cap > 0 {
                cap -= 1;
                line =
                    serde_json::to_string(&status_payload(cap)).unwrap_or_else(|_| "{}".to_owned());
            }
            println!("{line}");
        }
    } else {
        println!(
            "graph {} stale={} ({} nodes, {} edges, {} unparsed)",
            art.digest, stale, art.counts.nodes, art.counts.edges, art.counts.unparsed
        );
    }
    Ok(0)
}

#[cfg(test)]
mod tests;
