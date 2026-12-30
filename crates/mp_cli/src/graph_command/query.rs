//! `mp graph query`: deterministic read-only queries against `.mp/graph/graph.json`.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::graph_command::artifact::{detect_staleness, load_artifact, resolve_out_path};
use crate::graph_command::model::{GraphArtifact, GraphEdge, GraphNode};
use crate::graph_command::query_ops::{op_blast, op_snippet, resolve_symbol};
use crate::graph_command::scan::resolve_project_root;
use crate::{CliError, EXIT_VALIDATION};

const DEFAULT_FIND_LIMIT: usize = 10;
const DEFAULT_EDGE_LIMIT: usize = 10;

/// Options for `mp graph query`.
pub(crate) struct GraphQueryOptions {
    pub(crate) path: PathBuf,
    pub(crate) op: String,
    pub(crate) symbol: Option<String>,
    pub(crate) kind: Option<String>,
    pub(crate) direction: String,
    pub(crate) depth: Option<usize>,
    pub(crate) limit: Option<usize>,
    pub(crate) max_bytes: Option<usize>,
    pub(crate) scope: String,
    pub(crate) exclude_tests: bool,
    pub(crate) include_ambiguous: bool,
    pub(crate) out: Option<PathBuf>,
    pub(crate) allow_stale: bool,
    pub(crate) json: bool,
    pub(crate) verbose: bool,
}

/// Execute `mp graph query`.
pub(crate) fn run_query(opts: GraphQueryOptions) -> Result<u8, CliError> {
    if !matches!(
        opts.op.as_str(),
        "find" | "callers" | "callees" | "blast" | "snippet"
    ) {
        return emit_err(
            &opts,
            EXIT_VALIDATION,
            "GRAPH_UNKNOWN_OP",
            &format!(
                "unknown graph query op `{}`; expected find|callers|callees|blast|snippet",
                opts.op
            ),
            json!({}),
        );
    }
    let root = resolve_project_root(&opts.path)?;
    let out_path = resolve_out_path(&root, opts.out.as_deref())?;
    let Some(art) = load_artifact(&out_path)? else {
        return emit_err(
            &opts,
            EXIT_VALIDATION,
            "GRAPH_STALE",
            "graph artifact is missing",
            json!({ "stale": true, "stale_files": [], "hint": "run mp graph build" }),
        );
    };
    let stale_files = detect_staleness(&root, &art)?;
    let stale = !stale_files.is_empty();
    if stale && !opts.allow_stale {
        return emit_err(
            &opts,
            EXIT_VALIDATION,
            "GRAPH_STALE",
            "graph artifact is stale",
            json!({ "stale": true, "stale_files": stale_files, "hint": "run mp graph build" }),
        );
    }
    let graph_meta = json!({
        "graph_schema": art.graph_schema,
        "digest": art.digest,
        "stale": stale,
    });
    let mut payload = match opts.op.as_str() {
        "find" => op_find(&art, &opts, graph_meta),
        "callers" => op_edges(&art, &opts, graph_meta, true)?,
        "callees" => op_edges(&art, &opts, graph_meta, false)?,
        "blast" => op_blast(&art, &opts, graph_meta)?,
        "snippet" => op_snippet(&root, &art, &opts, graph_meta)?,
        _ => unreachable!(),
    };
    if let Some(code) = payload.get("exit_code").and_then(Value::as_u64) {
        if opts.json {
            crate::print_json_with(&payload, opts.verbose);
        } else {
            eprintln!(
                "{}",
                payload["error"].as_str().unwrap_or("graph query failed")
            );
        }
        return Ok(code as u8);
    }
    if stale {
        payload["stale_files"] = json!(stale_files);
    }
    if opts.json {
        if opts.verbose {
            crate::print_json_with(&payload, true);
        } else {
            fit_query_json(&mut payload);
            let line = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
            println!("{line}");
        }
    } else {
        println!("graph query {} ok", opts.op);
    }
    Ok(0)
}

fn fit_query_json(payload: &mut Value) {
    let encoded_len = |v: &Value| serde_json::to_string(v).map_or(0, |s| s.len() + 1);
    while encoded_len(payload) >= 2_048 {
        if let Some(arr) = payload.get_mut("stale_files").and_then(Value::as_array_mut)
            && !arr.is_empty()
        {
            arr.pop();
            continue;
        }
        let trimmed = trim_list(payload, "matches")
            || trim_list(payload, "edges")
            || trim_list(payload, "affected");
        if trimmed {
            continue;
        }
        if let Some(text) = payload
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_owned)
            && !text.is_empty()
        {
            let mut end = text.len().saturating_sub(64.max(text.len() / 4));
            while end > 0 && !text.is_char_boundary(end) {
                end -= 1;
            }
            let added = text.len() - end;
            let prev = payload["omitted_bytes"].as_u64().unwrap_or(0) as usize;
            let next_omitted = prev + added;
            payload["text"] = json!(&text[..end]);
            payload["truncated"] = json!(true);
            payload["omitted_bytes"] = json!(next_omitted);
            payload["counts"]["bytes"] = json!(end);
            payload["omitted"]["bytes"] = json!(next_omitted);
            continue;
        }
        break;
    }
}

fn trim_list(payload: &mut Value, key: &str) -> bool {
    let omitted_key = if key == "affected" { "nodes" } else { key };
    if let Some(arr) = payload.get_mut(key).and_then(Value::as_array_mut)
        && !arr.is_empty()
    {
        arr.pop();
        let prev = payload["omitted"][omitted_key].as_u64().unwrap_or(0);
        payload["omitted"][omitted_key] = json!(prev + 1);
        return true;
    }
    false
}

fn op_find(art: &GraphArtifact, opts: &GraphQueryOptions, graph: Value) -> Value {
    let q = opts.symbol.as_deref().unwrap_or("");
    let limit = if opts.verbose {
        opts.limit.unwrap_or(usize::MAX)
    } else {
        opts.limit.unwrap_or(DEFAULT_FIND_LIMIT)
    };
    let mut ranked: Vec<(u8, &GraphNode)> = art
        .nodes
        .iter()
        .filter(|n| node_allowed(n, opts))
        .filter_map(|n| {
            let rank = if q.is_empty() || n.id == q {
                0
            } else if n.name == q {
                1
            } else if n.id.starts_with(q) || n.name.starts_with(q) {
                2
            } else if n.id.contains(q) || n.name.contains(q) {
                3
            } else {
                return None;
            };
            Some((rank, n))
        })
        .collect();
    ranked.sort_by(|(ra, na), (rb, nb)| (*ra, na.id.as_bytes()).cmp(&(*rb, nb.id.as_bytes())));
    let total = ranked.len();
    let shown: Vec<&GraphNode> = ranked.into_iter().take(limit).map(|(_, n)| n).collect();
    json!({
        "ok": true, "command": "graph query", "op": "find", "graph": graph,
        "counts": { "matches": total },
        "omitted": { "matches": total.saturating_sub(shown.len()) },
        "matches": shown,
    })
}

fn op_edges(
    art: &GraphArtifact,
    opts: &GraphQueryOptions,
    graph: Value,
    incoming: bool,
) -> Result<Value, CliError> {
    let target = match resolve_symbol(art, opts.symbol.as_deref().unwrap_or("")) {
        Ok(node) => node,
        Err(err) => return Ok(err),
    };
    let limit = if opts.verbose {
        opts.limit.unwrap_or(usize::MAX)
    } else {
        opts.limit.unwrap_or(DEFAULT_EDGE_LIMIT)
    };
    let matched: Vec<&GraphEdge> = art
        .edges
        .iter()
        .filter(|e| {
            if incoming {
                e.to.as_deref() == Some(target.id.as_str())
            } else {
                e.from == target.id
            }
        })
        .collect();
    let total = matched.len();
    let shown: Vec<&GraphEdge> = matched.into_iter().take(limit).collect();
    let op = if incoming { "callers" } else { "callees" };
    Ok(json!({
        "ok": true, "command": "graph query", "op": op, "graph": graph,
        "symbol": target.id,
        "counts": { "edges": total },
        "omitted": { "edges": total.saturating_sub(shown.len()) },
        "edges": shown,
    }))
}

fn node_allowed(node: &GraphNode, opts: &GraphQueryOptions) -> bool {
    if let Some(kind) = &opts.kind
        && node.kind != *kind
    {
        return false;
    }
    if let Some(file) = &node.file {
        let is_test = file.contains("/tests/")
            || file.starts_with("tests/")
            || file.ends_with("_tests.rs")
            || file.contains("/test_");
        if (opts.exclude_tests || opts.scope == "src") && is_test {
            return false;
        }
    }
    true
}

fn emit_err(
    opts: &GraphQueryOptions,
    exit_code: u8,
    error_code: &str,
    error: &str,
    extra: Value,
) -> Result<u8, CliError> {
    if opts.json {
        let mut obj = json!({
            "ok": false, "command": "graph query", "op": opts.op,
            "exit_code": exit_code, "error_code": error_code, "error": error,
        });
        if let Some(map) = extra.as_object() {
            for (k, v) in map {
                obj[k] = v.clone();
            }
        }
        crate::print_json_with(&obj, opts.verbose);
    } else {
        eprintln!("{error_code}: {error}");
    }
    Ok(exit_code)
}
