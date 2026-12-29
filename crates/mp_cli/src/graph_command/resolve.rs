//! Precision-first cross-file and cross-language edge resolver for `mp graph`.

use std::collections::{BTreeMap, BTreeSet};

use crate::graph_command::model::{GraphEdge, GraphNode};
use crate::graph_command::resolve_paths::{
    apply_candidates, resolve_cross_lang_ref, resolve_rust_mod, resolve_rust_use,
};
use crate::graph_command::scan::ScannedProject;

pub(super) struct NameIndex<'a> {
    pub(super) rust_fns_by_file: BTreeMap<&'a str, BTreeMap<&'a str, Vec<&'a str>>>,
    pub(super) rust_fns_by_name: BTreeMap<&'a str, Vec<&'a str>>,
    pub(super) rust_classes_by_file: BTreeMap<&'a str, BTreeMap<&'a str, Vec<&'a str>>>,
    pub(super) rust_classes_by_name: BTreeMap<&'a str, Vec<&'a str>>,
    pub(super) luau_fns_by_file: BTreeMap<&'a str, BTreeMap<&'a str, Vec<&'a str>>>,
    pub(super) luau_fns_by_name: BTreeMap<&'a str, Vec<&'a str>>,
    pub(super) entities_by_name: BTreeMap<&'a str, Vec<&'a str>>,
    pub(super) prefabs_by_name: BTreeMap<&'a str, Vec<&'a str>>,
    pub(super) assets_by_key: BTreeMap<String, Vec<&'a str>>,
    pub(super) scenes_by_path: BTreeMap<&'a str, &'a str>,
    pub(super) files_set: BTreeSet<&'a str>,
}

impl<'a> NameIndex<'a> {
    fn build(nodes: &'a [GraphNode]) -> Self {
        let mut idx = Self {
            rust_fns_by_file: BTreeMap::new(),
            rust_fns_by_name: BTreeMap::new(),
            rust_classes_by_file: BTreeMap::new(),
            rust_classes_by_name: BTreeMap::new(),
            luau_fns_by_file: BTreeMap::new(),
            luau_fns_by_name: BTreeMap::new(),
            entities_by_name: BTreeMap::new(),
            prefabs_by_name: BTreeMap::new(),
            assets_by_key: BTreeMap::new(),
            scenes_by_path: BTreeMap::new(),
            files_set: BTreeSet::new(),
        };
        for n in nodes {
            let lang = n.meta.get("lang").and_then(|v| v.as_str()).unwrap_or("");
            let file = n.file.as_deref().unwrap_or("");
            match n.kind.as_str() {
                "file" => {
                    if let Some(f) = n.file.as_deref() {
                        idx.files_set.insert(f);
                    }
                }
                "function" if lang == "rust" => {
                    push_fn(
                        &mut idx.rust_fns_by_file,
                        &mut idx.rust_fns_by_name,
                        file,
                        &n.name,
                        &n.id,
                        "::",
                    );
                }
                "function" if lang == "luau" => {
                    push_fn(
                        &mut idx.luau_fns_by_file,
                        &mut idx.luau_fns_by_name,
                        file,
                        &n.name,
                        &n.id,
                        ".",
                    );
                }
                "class" if lang == "rust" => {
                    idx.rust_classes_by_file
                        .entry(file)
                        .or_default()
                        .entry(&n.name)
                        .or_default()
                        .push(&n.id);
                    idx.rust_classes_by_name
                        .entry(&n.name)
                        .or_default()
                        .push(&n.id);
                }
                "entity" => idx.entities_by_name.entry(&n.name).or_default().push(&n.id),
                "prefab" => idx.prefabs_by_name.entry(&n.name).or_default().push(&n.id),
                "asset" => {
                    idx.assets_by_key
                        .entry(n.name.clone())
                        .or_default()
                        .push(&n.id);
                    if let Some(f) = n.file.as_deref() {
                        idx.assets_by_key
                            .entry(f.to_owned())
                            .or_default()
                            .push(&n.id);
                    }
                }
                "scene" => {
                    if let Some(f) = n.file.as_deref() {
                        idx.scenes_by_path.insert(f, &n.id);
                    }
                }
                _ => {}
            }
        }
        idx
    }
}

fn push_fn<'a>(
    by_file: &mut BTreeMap<&'a str, BTreeMap<&'a str, Vec<&'a str>>>,
    by_name: &mut BTreeMap<&'a str, Vec<&'a str>>,
    file: &'a str,
    name: &'a str,
    id: &'a str,
    sep: &str,
) {
    by_file
        .entry(file)
        .or_default()
        .entry(name)
        .or_default()
        .push(id);
    by_name.entry(name).or_default().push(id);
    let short = if sep == "." {
        name.rsplit_once(['.', ':']).map(|(_, s)| s)
    } else {
        name.rsplit_once(sep).map(|(_, s)| s)
    };
    if let Some(s) = short {
        by_file
            .entry(file)
            .or_default()
            .entry(s)
            .or_default()
            .push(id);
        by_name.entry(s).or_default().push(id);
    }
}

/// Resolve unresolved code and cross-language edges in place without guessing.
pub(crate) fn resolve_edges(
    project: &ScannedProject,
    nodes: &[GraphNode],
    edges: &mut [GraphEdge],
) {
    let idx = NameIndex::build(nodes);
    let crate_names: BTreeSet<&str> = project.crates.keys().map(String::as_str).collect();
    for edge in edges.iter_mut() {
        if edge.origin == "data" || edge.origin == "lexer" {
            continue;
        }
        if edge.to.is_some() || edge.kind == "decorates" {
            continue;
        }
        let file = edge.site.file.as_str();
        if file.ends_with(".rs") {
            resolve_rust_edge(edge, &idx, &crate_names, project);
        } else if file.ends_with(".luau") {
            resolve_luau_edge(edge, &idx);
        }
    }
}

fn resolve_rust_edge(
    edge: &mut GraphEdge,
    idx: &NameIndex<'_>,
    crate_names: &BTreeSet<&str>,
    project: &ScannedProject,
) {
    let file = edge.site.file.as_str();
    match edge.kind.as_str() {
        "imports" => {
            let resolved = if let Some(m) = edge.target.strip_prefix("mod::") {
                resolve_rust_mod(file, m, &idx.files_set)
            } else {
                resolve_rust_use(file, &edge.target, &idx.files_set, crate_names, project)
            };
            if let Some(t) = resolved {
                edge.to = Some(format!("file:{t}"));
                edge.confidence = "verified".to_owned();
            } else {
                edge.external = Some(true);
                edge.confidence = "unknown".to_owned();
            }
        }
        "calls" | "registers_system" => {
            let short = edge.target.rsplit("::").next().unwrap_or(&edge.target);
            let local = idx
                .rust_fns_by_file
                .get(file)
                .and_then(|m| m.get(edge.target.as_str()).or_else(|| m.get(short)));
            let global = idx
                .rust_fns_by_name
                .get(edge.target.as_str())
                .or_else(|| idx.rust_fns_by_name.get(short));
            if apply_candidates(edge, local, "verified") {
                return;
            }
            if !apply_candidates(edge, global, "inferred") {
                edge.external = Some(true);
                edge.confidence = "unknown".to_owned();
            }
        }
        "extends" | "instantiates" => {
            let short = edge.target.rsplit("::").next().unwrap_or(&edge.target);
            let local = idx
                .rust_classes_by_file
                .get(file)
                .and_then(|m| m.get(short));
            let global = idx.rust_classes_by_name.get(short);
            if apply_candidates(edge, local, "verified") {
                return;
            }
            if !apply_candidates(edge, global, "inferred") {
                edge.external = Some(true);
                edge.confidence = "unknown".to_owned();
            }
        }
        "references" => resolve_cross_lang_ref(edge, idx),
        _ => {}
    }
}

fn resolve_luau_edge(edge: &mut GraphEdge, idx: &NameIndex<'_>) {
    let file = edge.site.file.as_str();
    match edge.kind.as_str() {
        "imports" => {
            if idx.files_set.contains(edge.target.as_str()) {
                edge.to = Some(format!("file:{}", edge.target));
                edge.confidence = "verified".to_owned();
            } else {
                edge.confidence = "unknown".to_owned();
            }
        }
        "calls" => {
            if edge.target.starts_with("mp.") || edge.target.starts_with("mp:") {
                edge.external = Some(true);
                edge.confidence = "unknown".to_owned();
                return;
            }
            let short = edge
                .target
                .rsplit(['.', ':'])
                .next()
                .unwrap_or(&edge.target);
            let local = idx
                .luau_fns_by_file
                .get(file)
                .and_then(|m| m.get(edge.target.as_str()).or_else(|| m.get(short)));
            let global = idx
                .luau_fns_by_name
                .get(edge.target.as_str())
                .or_else(|| idx.luau_fns_by_name.get(short));
            if apply_candidates(edge, local, "verified") {
                return;
            }
            if !apply_candidates(edge, global, "inferred") {
                edge.external = Some(true);
                edge.confidence = "unknown".to_owned();
            }
        }
        "instantiates" => {
            if let Some(scene_id) = idx.scenes_by_path.get(edge.target.as_str()) {
                edge.to = Some((*scene_id).to_owned());
                edge.confidence = "verified".to_owned();
            } else if !apply_candidates(
                edge,
                idx.prefabs_by_name.get(edge.target.as_str()),
                "verified",
            ) {
                edge.confidence = "unknown".to_owned();
            }
        }
        "references" => resolve_cross_lang_ref(edge, idx),
        _ => {}
    }
}
