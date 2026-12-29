//! Data model and deterministic ordering for `mp graph` artifacts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Current on-disk schema version for `.mp/graph/graph.json`.
pub(crate) const GRAPH_SCHEMA_VERSION: u32 = 1;
/// Complete deterministic project graph artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GraphArtifact {
    pub(crate) graph_schema: u32,
    pub(crate) project: String,
    pub(crate) roots: Vec<String>,
    pub(crate) digest: String,
    pub(crate) complete: bool,
    pub(crate) files: BTreeMap<String, String>,
    pub(crate) counts: GraphCounts,
    pub(crate) nodes: Vec<GraphNode>,
    pub(crate) edges: Vec<GraphEdge>,
    pub(crate) diagnostics: Vec<GraphDiagnostic>,
}
/// Summary counters stored in a graph artifact and status payloads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GraphCounts {
    pub(crate) files: usize,
    pub(crate) nodes: usize,
    pub(crate) edges: usize,
    pub(crate) diagnostics: usize,
    pub(crate) by_kind: BTreeMap<String, usize>,
    pub(crate) unparsed: usize,
}
/// One node in the project graph.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GraphNode {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) span: Option<NodeSpan>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) meta: BTreeMap<String, Value>,
}
/// Optional 1-based source span for a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NodeSpan {
    pub(crate) start_line: u32,
    pub(crate) end_line: u32,
    pub(crate) start_col: u32,
    pub(crate) end_col: u32,
}

/// One directed edge in the project graph.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GraphEdge {
    pub(crate) kind: String,
    pub(crate) from: String,
    pub(crate) to: Option<String>,
    pub(crate) target: String,
    pub(crate) origin: String,
    pub(crate) confidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) external: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) candidates: Option<Vec<String>>,
    pub(crate) site: EdgeSite,
}

/// Location where an edge originates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct EdgeSite {
    pub(crate) file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) col: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pointer: Option<String>,
}

/// Non-fatal diagnostic recorded during scanning or extraction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GraphDiagnostic {
    pub(crate) file: String,
    pub(crate) code: String,
    pub(crate) message: String,
}

/// Total deterministic sort key for a [`GraphEdge`] (`to: None` sorts first).
#[rustfmt::skip]
pub(crate) fn edge_sort_key(e: &GraphEdge) -> (&str, &str, bool, &str, &str, u32, u32, &str, &str) {
    (e.kind.as_str(), e.from.as_str(), e.to.is_some(), e.to.as_deref().unwrap_or(""), e.site.file.as_str(), e.site.line.unwrap_or(0), e.site.col.unwrap_or(0), e.site.pointer.as_deref().unwrap_or(""), e.target.as_str())
}

/// Sort and deduplicate nodes, edges, and diagnostics into canonical byte order.
pub(crate) fn sort_and_dedup(
    nodes: &mut Vec<GraphNode>,
    edges: &mut Vec<GraphEdge>,
    diagnostics: &mut Vec<GraphDiagnostic>,
) {
    nodes.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));
    nodes.dedup_by(|a, b| a.id == b.id);

    edges.sort_by(|a, b| edge_sort_key(a).cmp(&edge_sort_key(b)));
    edges.dedup_by(|a, b| edge_sort_key(a) == edge_sort_key(b));

    diagnostics.sort_by(|a, b| {
        (a.file.as_bytes(), a.code.as_bytes(), a.message.as_bytes()).cmp(&(
            b.file.as_bytes(),
            b.code.as_bytes(),
            b.message.as_bytes(),
        ))
    });
    diagnostics.dedup();
}

/// Recompute [`GraphCounts`] from sorted graph collections.
pub(crate) fn compute_counts(
    files: &BTreeMap<String, String>,
    nodes: &[GraphNode],
    edges: &[GraphEdge],
    diagnostics: &[GraphDiagnostic],
) -> GraphCounts {
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut unparsed = 0usize;
    for node in nodes {
        *by_kind.entry(node.kind.clone()).or_default() += 1;
        if node.meta.get("parsed").and_then(Value::as_bool) == Some(false) {
            unparsed += 1;
        }
    }
    GraphCounts {
        files: files.len(),
        nodes: nodes.len(),
        edges: edges.len(),
        diagnostics: diagnostics.len(),
        by_kind,
        unparsed,
    }
}

/// Construct a code-origin edge site with 1-based line and column.
pub(crate) fn code_site(file: &str, line: u32, col: u32) -> EdgeSite {
    EdgeSite {
        file: file.to_owned(),
        line: Some(line),
        col: Some(col),
        pointer: None,
    }
}

/// Construct a code-origin [`GraphEdge`] with explicit origin and confidence.
#[allow(clippy::too_many_arguments)]
pub(crate) fn code_edge(
    kind: &str,
    from: String,
    to: Option<String>,
    target: String,
    origin: &str,
    confidence: &str,
    file: &str,
    line: u32,
    col: u32,
) -> GraphEdge {
    GraphEdge {
        kind: kind.to_owned(),
        from,
        to,
        target,
        origin: origin.to_owned(),
        confidence: confidence.to_owned(),
        external: None,
        candidates: None,
        site: code_site(file, line, col),
    }
}

/// Construct a verified data-origin edge site with an optional JSON pointer.
pub(crate) fn data_site(file: &str, pointer: Option<String>) -> EdgeSite {
    EdgeSite {
        file: file.to_owned(),
        line: None,
        col: None,
        pointer,
    }
}

/// Construct a verified data-origin [`GraphEdge`].
pub(crate) fn data_edge(
    kind: &str,
    from: String,
    to: Option<String>,
    target: String,
    file: &str,
    pointer: Option<String>,
) -> GraphEdge {
    GraphEdge {
        kind: kind.to_owned(),
        from,
        to,
        target,
        origin: "data".to_owned(),
        confidence: "verified".to_owned(),
        external: None,
        candidates: None,
        site: data_site(file, pointer),
    }
}

/// Resolve a project-relative reference against `base_dir`, rejecting escapes.
pub(crate) fn normalize_project_ref(base_dir: &str, reference: &str) -> Result<String, String> {
    let normalized = reference.replace('\\', "/");
    if normalized.is_empty() {
        return Err("empty reference".to_owned());
    }
    let bytes = normalized.as_bytes();
    if normalized.starts_with('/')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
    {
        return Err(format!("reference `{reference}` escapes project root"));
    }
    let mut parts: Vec<&str> = base_dir
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".")
        .collect();
    for seg in normalized.split('/') {
        match seg {
            "" | "." => {}
            ".." if parts.pop().is_none() => {
                return Err(format!("reference `{reference}` escapes project root"));
            }
            ".." => {}
            other => parts.push(other),
        }
    }
    (!parts.is_empty())
        .then(|| parts.join("/"))
        .ok_or_else(|| format!("reference `{reference}` resolves to empty path"))
}

/// Normalize a user-supplied digest string to carry the `sha256:` prefix.
pub(crate) fn normalize_digest(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("sha256:") {
        trimmed.to_owned()
    } else {
        format!("sha256:{trimmed}")
    }
}

/// Emit a structured failure envelope for `mp graph build`/`status`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_failure(
    json_out: bool,
    verbose: bool,
    command: &str,
    exit_code: u8,
    error_code: &str,
    error: &str,
    expected_digest: Option<String>,
    actual_digest: Option<String>,
) {
    if json_out {
        let mut obj = serde_json::json!({
            "ok": false,
            "command": command,
            "exit_code": exit_code,
            "error_code": error_code,
            "error": error,
        });
        if let Some(exp) = expected_digest {
            obj["expected_digest"] = serde_json::json!(exp);
        }
        if let Some(act) = actual_digest {
            obj["actual_digest"] = serde_json::json!(act);
        }
        crate::print_json_with(&obj, verbose);
    } else {
        eprintln!("{error_code}: {error}");
    }
}
