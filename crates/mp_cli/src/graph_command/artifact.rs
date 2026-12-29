//! Deterministic artifact serialization, SHA-256 digesting, incremental cache,
//! and staleness detection for `mp graph`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mp_tools::sha256::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::CliError;
use crate::graph_command::data_extract::{FileExtract, extract_file, finalize_structure};
use crate::graph_command::model::{
    GRAPH_SCHEMA_VERSION, GraphArtifact, GraphEdge, GraphNode, compute_counts, sort_and_dedup,
};
use crate::graph_command::resolve::resolve_edges;
use crate::graph_command::scan::{ScannedProject, scan_project};
use crate::headless_env::write_atomic;
use crate::mcp_command::guard::{canonicalize_root, contain_path};

/// Default project-relative path for the serialized graph artifact.
pub(crate) const DEFAULT_GRAPH_REL: &str = ".mp/graph/graph.json";
/// Default project-relative path for the incremental extraction cache.
pub(crate) const DEFAULT_CACHE_REL: &str = ".mp/graph/cache.json";

const CACHE_SCHEMA_VERSION: u32 = 2;

#[derive(Serialize)]
struct DigestInput<'a> {
    graph_schema: u32,
    project: &'a str,
    roots: &'a [String],
    files: &'a BTreeMap<String, String>,
    nodes: &'a [GraphNode],
    edges: &'a [GraphEdge],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct GraphCache {
    schema: u32,
    entries: BTreeMap<String, CachedFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CachedFile {
    sha256: String,
    size: u64,
    mtime_ns: u128,
    extract: FileExtract,
}

/// Result of building a graph artifact in memory.
pub(crate) struct BuiltGraph {
    pub(crate) artifact: GraphArtifact,
    pub(crate) cache_json: Vec<u8>,
    pub(crate) cache_hits: usize,
    pub(crate) cache_misses: usize,
    pub(crate) rust_parsed: usize,
}

/// Compute the deterministic `sha256:<hex>` digest over structural graph fields.
///
/// Intentionally excludes `counts`, `omitted`, `complete`, `diagnostics`, and
/// any timestamps so identical source graphs always yield the same digest.
pub(crate) fn compute_digest(artifact: &GraphArtifact) -> Result<String, CliError> {
    let input = DigestInput {
        graph_schema: artifact.graph_schema,
        project: &artifact.project,
        roots: &artifact.roots,
        files: &artifact.files,
        nodes: &artifact.nodes,
        edges: &artifact.edges,
    };
    let bytes = serde_json::to_vec(&input)
        .map_err(|e| CliError::toolchain(format!("failed to serialize graph digest input: {e}")))?;
    Ok(format!("sha256:{}", sha256_hex(&[bytes.as_slice()])))
}

/// Build a complete sorted [`GraphArtifact`] using the hash-authoritative cache.
pub(crate) fn build_graph(
    project: &ScannedProject,
    cache_path: &Path,
) -> Result<BuiltGraph, CliError> {
    let prev = load_cache(cache_path);
    let mut next = GraphCache {
        schema: CACHE_SCHEMA_VERSION,
        entries: BTreeMap::new(),
    };
    let mut files = BTreeMap::new();
    let mut extracts = Vec::with_capacity(project.files.len());
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut diagnostics = project.diagnostics.clone();
    let mut cache_hits = 0usize;
    let mut cache_misses = 0usize;
    let mut rust_parsed = 0usize;

    for scanned in &project.files {
        files.insert(scanned.rel_path.clone(), scanned.sha256.clone());
        let in_cargo_scope = project
            .crates
            .values()
            .any(|d| d == "." || scanned.rel_path.starts_with(&format!("{d}/")));
        let cached = prev
            .entries
            .get(&scanned.rel_path)
            .filter(|entry| !scanned.too_large && entry.sha256 == scanned.sha256);
        let extract = if let Some(hit) = cached {
            cache_hits += 1;
            hit.extract.clone()
        } else {
            cache_misses += 1;
            if in_cargo_scope && scanned.rel_path.ends_with(".rs") && !scanned.too_large {
                rust_parsed += 1;
            }
            extract_file(scanned, in_cargo_scope)
        };
        if !scanned.too_large {
            next.entries.insert(
                scanned.rel_path.clone(),
                CachedFile {
                    sha256: scanned.sha256.clone(),
                    size: scanned.size,
                    mtime_ns: scanned.mtime_ns,
                    extract: extract.clone(),
                },
            );
        }
        nodes.extend(extract.nodes.clone());
        edges.extend(extract.edges.clone());
        diagnostics.extend(extract.diagnostics.clone());
        extracts.push((scanned.rel_path.clone(), extract));
    }

    finalize_structure(project, &extracts, &mut nodes, &mut edges);
    resolve_edges(project, &nodes, &mut edges);
    sort_and_dedup(&mut nodes, &mut edges, &mut diagnostics);
    let counts = compute_counts(&files, &nodes, &edges, &diagnostics);
    let complete = diagnostics.is_empty();
    let mut artifact = GraphArtifact {
        graph_schema: GRAPH_SCHEMA_VERSION,
        project: project.project_name.clone(),
        roots: project.roots.clone(),
        digest: String::new(),
        complete,
        files,
        counts,
        nodes,
        edges,
        diagnostics,
    };
    artifact.digest = compute_digest(&artifact)?;
    let cache_json = serde_json::to_vec(&next)
        .map_err(|e| CliError::toolchain(format!("failed to encode graph cache: {e}")))?;
    Ok(BuiltGraph {
        artifact,
        cache_json,
        cache_hits,
        cache_misses,
        rust_parsed,
    })
}

/// Resolve the artifact output path, rejecting escapes outside `root`.
pub(crate) fn resolve_out_path(root: &Path, out: Option<&Path>) -> Result<PathBuf, CliError> {
    match out {
        None => Ok(root.join(DEFAULT_GRAPH_REL)),
        Some(custom) => {
            let canon = canonicalize_root(root);
            let raw = custom.to_string_lossy();
            contain_path(&canon, &raw, "out", false)
                .map(PathBuf::from)
                .map_err(|(_, val)| {
                    CliError::validation(
                        val["error"]
                            .as_str()
                            .unwrap_or("invalid --out path")
                            .to_owned(),
                    )
                })
        }
    }
}

/// Atomically write the artifact JSON to `out_path` and cache JSON to `cache_path`.
pub(crate) fn write_artifact_and_cache(
    artifact: &GraphArtifact,
    out_path: &Path,
    cache_bytes: &[u8],
    cache_path: &Path,
) -> Result<(), CliError> {
    let mut bytes = serde_json::to_vec_pretty(artifact)
        .map_err(|e| CliError::toolchain(format!("failed to serialize graph artifact: {e}")))?;
    bytes.push(b'\n');
    write_atomic(out_path, &bytes)?;
    let _ = write_atomic(cache_path, cache_bytes);
    Ok(())
}

/// Load a graph artifact from disk; returns `Ok(None)` when absent.
pub(crate) fn load_artifact(path: &Path) -> Result<Option<GraphArtifact>, CliError> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = std::fs::read(path).map_err(|e| {
        CliError::asset(format!(
            "GRAPH_ARTIFACT_UNREADABLE: could not read {}: {e}",
            path.display()
        ))
    })?;
    let artifact: GraphArtifact = serde_json::from_slice(&bytes).map_err(|e| {
        CliError::asset(format!(
            "GRAPH_ARTIFACT_UNREADABLE: invalid JSON in {}: {e}",
            path.display()
        ))
    })?;
    if artifact.graph_schema != GRAPH_SCHEMA_VERSION {
        return Err(CliError::asset(format!(
            "GRAPH_ARTIFACT_UNREADABLE: unsupported graph_schema {} (expected {GRAPH_SCHEMA_VERSION})",
            artifact.graph_schema
        )));
    }
    Ok(Some(artifact))
}

/// Detect added, removed, or SHA-256-changed files relative to `artifact.files`.
pub(crate) fn detect_staleness(
    root: &Path,
    artifact: &GraphArtifact,
) -> Result<Vec<String>, CliError> {
    let scanned = scan_project(root)?;
    let current: BTreeMap<&str, &str> = scanned
        .files
        .iter()
        .map(|f| (f.rel_path.as_str(), f.sha256.as_str()))
        .collect();
    let mut stale = Vec::new();
    for (rel, old_hash) in &artifact.files {
        match current.get(rel.as_str()) {
            Some(new_hash) if *new_hash == old_hash.as_str() => {}
            _ => stale.push(rel.clone()),
        }
    }
    for rel in current.keys() {
        if !artifact.files.contains_key(*rel) {
            stale.push((*rel).to_owned());
        }
    }
    stale.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    stale.dedup();
    Ok(stale)
}

fn load_cache(path: &Path) -> GraphCache {
    let Ok(bytes) = std::fs::read(path) else {
        return GraphCache::default();
    };
    let Ok(cache) = serde_json::from_slice::<GraphCache>(&bytes) else {
        return GraphCache::default();
    };
    if cache.schema == CACHE_SCHEMA_VERSION {
        cache
    } else {
        GraphCache::default()
    }
}
