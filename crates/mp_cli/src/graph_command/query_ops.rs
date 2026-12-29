//! Blast-radius BFS, snippet extraction, and symbol resolution helpers for `mp graph query`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use serde_json::{Value, json};

use crate::graph_command::model::{GraphArtifact, GraphNode};
use crate::graph_command::query::GraphQueryOptions;
use crate::graph_command::scan::normalize_lf;
use crate::{CliError, EXIT_VALIDATION};

const DEFAULT_BLAST_LIMIT: usize = 20;
const DEFAULT_BLAST_DEPTH: usize = 2;
const MAX_BLAST_DEPTH: usize = 8;
const DEFAULT_MAX_BYTES: usize = 2_000;

/// Execute cycle-safe BFS blast-radius query sorted by `(depth, id)`.
pub(crate) fn op_blast(
    art: &GraphArtifact,
    opts: &GraphQueryOptions,
    graph: Value,
) -> Result<Value, CliError> {
    let start = match resolve_symbol(art, opts.symbol.as_deref().unwrap_or("")) {
        Ok(node) => node,
        Err(err) => return Ok(err),
    };
    let max_depth = opts
        .depth
        .unwrap_or(DEFAULT_BLAST_DEPTH)
        .min(MAX_BLAST_DEPTH);
    let reverse = opts.direction != "forward";
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut unresolved_edges = 0usize;
    for e in &art.edges {
        if !opts.include_ambiguous && e.confidence == "unknown" {
            continue;
        }
        let Some(to) = e.to.as_deref() else {
            unresolved_edges += 1;
            continue;
        };
        if reverse {
            adj.entry(to).or_default().push(e.from.as_str());
        } else {
            adj.entry(e.from.as_str()).or_default().push(to);
        }
    }
    let mut visited: BTreeSet<String> = BTreeSet::from([start.id.clone()]);
    let mut queue: VecDeque<(String, usize)> = VecDeque::from([(start.id.clone(), 0)]);
    let mut reached: Vec<(usize, String)> = Vec::new();
    let mut truncated_by_depth = false;
    while let Some((cur, depth)) = queue.pop_front() {
        let Some(nexts) = adj.get(cur.as_str()) else {
            continue;
        };
        for next in nexts {
            if visited.contains(*next) {
                continue;
            }
            if depth >= max_depth {
                truncated_by_depth = true;
                continue;
            }
            visited.insert((*next).to_owned());
            reached.push((depth + 1, (*next).to_owned()));
            queue.push_back(((*next).to_owned(), depth + 1));
        }
    }
    reached.sort_by(|(da, ia), (db, ib)| (*da, ia.as_bytes()).cmp(&(*db, ib.as_bytes())));
    let limit = if opts.verbose {
        opts.limit.unwrap_or(usize::MAX)
    } else {
        opts.limit.unwrap_or(DEFAULT_BLAST_LIMIT)
    };
    let total = reached.len();
    let shown: Vec<Value> = reached
        .into_iter()
        .take(limit)
        .map(|(depth, id)| json!({ "id": id, "depth": depth }))
        .collect();
    Ok(json!({
        "ok": true, "command": "graph query", "op": "blast", "graph": graph,
        "symbol": start.id, "direction": if reverse { "reverse" } else { "forward" },
        "depth": max_depth, "truncated_by_depth": truncated_by_depth,
        "counts": { "nodes": total, "unresolved_edges": unresolved_edges },
        "omitted": { "nodes": total.saturating_sub(shown.len()) },
        "affected": shown,
    }))
}

/// Extract an LF-normalized source snippet bounded by `--max-bytes`.
pub(crate) fn op_snippet(
    root: &Path,
    art: &GraphArtifact,
    opts: &GraphQueryOptions,
    graph: Value,
) -> Result<Value, CliError> {
    let node = match resolve_symbol(art, opts.symbol.as_deref().unwrap_or("")) {
        Ok(n) => n,
        Err(err) => return Ok(err),
    };
    let max_bytes = opts.max_bytes.unwrap_or(DEFAULT_MAX_BYTES);
    let Some(rel) = node.file.as_deref() else {
        return Ok(unknown_span(&node.id, graph));
    };
    let Ok(raw) = std::fs::read(root.join(rel)) else {
        return Ok(unknown_span(&node.id, graph));
    };
    let lf = normalize_lf(&raw);
    let Ok(full) = std::str::from_utf8(&lf) else {
        return Ok(unknown_span(&node.id, graph));
    };
    let slice = match node.span {
        Some(sp) => full
            .lines()
            .skip(sp.start_line.saturating_sub(1) as usize)
            .take(sp.end_line.saturating_sub(sp.start_line) as usize + 1)
            .collect::<Vec<_>>()
            .join("\n"),
        None => full.to_owned(),
    };
    let (text, truncated, omitted_bytes) = truncate_utf8(&slice, max_bytes);
    Ok(json!({
        "ok": true, "command": "graph query", "op": "snippet", "graph": graph,
        "symbol": node.id, "file": rel, "span": node.span, "text": text,
        "truncated": truncated, "omitted_bytes": omitted_bytes,
        "counts": { "bytes": text.len() }, "omitted": { "bytes": omitted_bytes },
    }))
}

/// Resolve an exact node id or unique bare name.
pub(crate) fn resolve_symbol<'a>(
    art: &'a GraphArtifact,
    query: &str,
) -> Result<&'a GraphNode, Value> {
    if let Some(exact) = art.nodes.iter().find(|n| n.id == query) {
        return Ok(exact);
    }
    let named: Vec<&GraphNode> = art.nodes.iter().filter(|n| n.name == query).collect();
    match named.len() {
        1 => Ok(named[0]),
        0 => Err(json!({
            "ok": false, "command": "graph query", "exit_code": EXIT_VALIDATION,
            "error_code": "GRAPH_SYMBOL_NOT_FOUND",
            "error": format!("symbol `{query}` not found in graph"),
        })),
        _ => {
            let candidates: Vec<&str> = named.iter().take(10).map(|n| n.id.as_str()).collect();
            Err(json!({
                "ok": false, "command": "graph query", "exit_code": EXIT_VALIDATION,
                "error_code": "GRAPH_SYMBOL_AMBIGUOUS", "ambiguous": true,
                "candidates": candidates,
                "error": format!("symbol `{query}` matches {} nodes", named.len()),
            }))
        }
    }
}

fn unknown_span(symbol: &str, graph: Value) -> Value {
    json!({
        "ok": true, "command": "graph query", "op": "snippet", "graph": graph,
        "symbol": symbol, "span": null, "reason": "span_unknown", "text": null,
        "counts": { "bytes": 0 }, "omitted": { "bytes": 0 },
    })
}

fn truncate_utf8(s: &str, max_bytes: usize) -> (String, bool, usize) {
    if s.len() <= max_bytes {
        return (s.to_owned(), false, 0);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    (s[..end].to_owned(), true, s.len() - end)
}
