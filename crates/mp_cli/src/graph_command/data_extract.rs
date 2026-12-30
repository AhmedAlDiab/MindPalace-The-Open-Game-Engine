//! Deterministic data-layer extractor for `mp graph` (manifest, files, modules,
//! crates, assets, and shared component nodes).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::graph_command::luau_extract::extract_luau;
use crate::graph_command::model::{
    GraphDiagnostic, GraphEdge, GraphNode, data_edge, normalize_project_ref,
};
use crate::graph_command::rust_extract::extract_rust;
use crate::graph_command::scan::{ScannedFile, ScannedProject, normalize_lf};
use crate::graph_command::scene_extract::extract_scene;

/// Extracted graph records for one file (cacheable by SHA-256).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileExtract {
    pub(crate) nodes: Vec<GraphNode>,
    pub(crate) edges: Vec<GraphEdge>,
    pub(crate) diagnostics: Vec<GraphDiagnostic>,
    pub(crate) component_usages: BTreeMap<String, usize>,
}

/// Extract verified data-layer and AST-layer nodes and edges from one scanned file.
pub(crate) fn extract_file(file: &ScannedFile, in_cargo_scope: bool) -> FileExtract {
    let mut out = FileExtract::default();
    let rel = file.rel_path.as_str();
    let mod_dir = parent_dir(rel);
    let mut file_meta = BTreeMap::new();
    if file.sha256.len() >= 16 {
        file_meta.insert("sha256".to_owned(), json!(&file.sha256[..16]));
    }
    if let Some(lines) = file.lines {
        file_meta.insert("lines".to_owned(), json!(lines));
    }
    file_meta.insert("parsed".to_owned(), json!(!file.too_large));

    let mut file_node = GraphNode {
        id: format!("file:{rel}"),
        kind: "file".to_owned(),
        name: rel.rsplit('/').next().unwrap_or(rel).to_owned(),
        file: Some(rel.to_owned()),
        span: None,
        meta: file_meta,
    };
    out.edges.push(data_edge(
        "contains",
        format!("module:{mod_dir}"),
        Some(file_node.id.clone()),
        file_node.id.clone(),
        rel,
        None,
    ));

    if !file.too_large {
        if rel == "mindpalace.toml" {
            let ok = extract_manifest(file, &mut out);
            file_node.meta.insert("parsed".to_owned(), json!(ok));
        } else if is_scene_file(rel) {
            let ok = extract_scene(file, &mut out);
            file_node.meta.insert("parsed".to_owned(), json!(ok));
        } else if is_asset_file(rel) {
            extract_asset(file, &mut out);
        } else if in_cargo_scope && rel.ends_with(".rs") {
            let ok = extract_rust(file, &mut out);
            file_node.meta.insert("parsed".to_owned(), json!(ok));
        } else if rel.starts_with("scripts/") && rel.ends_with(".luau") {
            let ok = extract_luau(file, &mut out);
            file_node.meta.insert("parsed".to_owned(), json!(ok));
        }
    }
    out.nodes.push(file_node);
    out
}

/// Synthesize structural `crate`, `module`, and shared `component` nodes.
pub(crate) fn finalize_structure(
    project: &ScannedProject,
    extracts: &[(String, FileExtract)],
    nodes: &mut Vec<GraphNode>,
    edges: &mut Vec<GraphEdge>,
) {
    let mut modules: BTreeSet<String> = BTreeSet::new();
    let mut component_counts: BTreeMap<String, usize> = BTreeMap::new();
    for (rel, ext) in extracts {
        modules.insert(parent_dir(rel).to_owned());
        for (comp, count) in &ext.component_usages {
            *component_counts.entry(comp.clone()).or_default() += count;
        }
    }
    for (name, dir) in &project.crates {
        let crate_id = format!("crate:{name}");
        nodes.push(GraphNode {
            id: crate_id.clone(),
            kind: "crate".to_owned(),
            name: name.clone(),
            file: None,
            span: None,
            meta: BTreeMap::from([("dir".to_owned(), json!(dir))]),
        });
        for mod_dir in &modules {
            if dir == "." || mod_dir == dir || mod_dir.starts_with(&format!("{dir}/")) {
                edges.push(data_edge(
                    "contains",
                    crate_id.clone(),
                    Some(format!("module:{mod_dir}")),
                    format!("module:{mod_dir}"),
                    dir,
                    None,
                ));
            }
        }
    }
    for mod_dir in modules {
        nodes.push(GraphNode {
            id: format!("module:{mod_dir}"),
            kind: "module".to_owned(),
            name: mod_dir,
            file: None,
            span: None,
            meta: BTreeMap::new(),
        });
    }
    for (comp, usage_count) in component_counts {
        nodes.push(GraphNode {
            id: format!("component:{comp}"),
            kind: "component".to_owned(),
            name: comp,
            file: None,
            span: None,
            meta: BTreeMap::from([("usage_count".to_owned(), json!(usage_count))]),
        });
    }
}

/// Add a containment-checked `references` edge or emit `ASSET_OUTSIDE_PROJECT`.
pub(crate) fn add_ref_edge(
    from: &str,
    file_rel: &str,
    base_dir: &str,
    reference: &str,
    target_prefix: &str,
    pointer: &str,
    out: &mut FileExtract,
) {
    match normalize_project_ref(base_dir, reference) {
        Ok(norm) => {
            out.edges.push(data_edge(
                "references",
                from.to_owned(),
                Some(format!("{target_prefix}:{norm}")),
                norm,
                file_rel,
                Some(pointer.to_owned()),
            ));
        }
        Err(message) => {
            out.diagnostics.push(GraphDiagnostic {
                file: file_rel.to_owned(),
                code: "ASSET_OUTSIDE_PROJECT".to_owned(),
                message,
            });
        }
    }
}

/// Return the normalized parent directory of `rel`, or `"."` for root files.
pub(crate) fn parent_dir(rel: &str) -> &str {
    match rel.rsplit_once('/') {
        Some((dir, _)) if !dir.is_empty() => dir,
        _ => ".",
    }
}

fn extract_manifest(file: &ScannedFile, out: &mut FileExtract) -> bool {
    let Ok(raw) = std::fs::read(&file.abs_path) else {
        return false;
    };
    let lf = normalize_lf(&raw);
    let Ok(text) = std::str::from_utf8(&lf) else {
        return false;
    };
    let Ok(val) = toml::from_str::<toml::Value>(text) else {
        out.diagnostics.push(GraphDiagnostic {
            file: file.rel_path.clone(),
            code: "GRAPH_PARSE_FAILED".to_owned(),
            message: "failed to parse mindpalace.toml".to_owned(),
        });
        return false;
    };
    let manifest_id = format!("file:{}", file.rel_path);
    if let Some(scene_ref) = val
        .get("project")
        .and_then(|p| p.get("main_scene"))
        .and_then(toml::Value::as_str)
    {
        add_ref_edge(
            &manifest_id,
            &file.rel_path,
            "",
            scene_ref,
            "scene",
            "$.project.main_scene",
            out,
        );
    }
    if let Some(script_ref) = val
        .get("scripting")
        .and_then(|s| s.get("entry"))
        .and_then(toml::Value::as_str)
    {
        add_ref_edge(
            &manifest_id,
            &file.rel_path,
            "",
            script_ref,
            "file",
            "$.scripting.entry",
            out,
        );
    }
    true
}

fn extract_asset(file: &ScannedFile, out: &mut FileExtract) {
    let rel = file.rel_path.as_str();
    let mut meta = BTreeMap::from([("asset_kind".to_owned(), json!(asset_kind(rel)))]);
    if rel.ends_with(".atlas.json")
        && let Ok(raw) = std::fs::read(&file.abs_path)
        && let Ok(atlas) =
            serde_json::from_slice::<mp_schema::assets::AtlasMeta>(&normalize_lf(&raw))
    {
        meta.insert("frames".to_owned(), json!(atlas.frames.len()));
    }
    let asset_id = format!("asset:{rel}");
    out.nodes.push(GraphNode {
        id: asset_id.clone(),
        kind: "asset".to_owned(),
        name: rel.rsplit('/').next().unwrap_or(rel).to_owned(),
        file: Some(rel.to_owned()),
        span: None,
        meta,
    });
    out.edges.push(data_edge(
        "contains",
        format!("file:{rel}"),
        Some(asset_id.clone()),
        asset_id,
        rel,
        None,
    ));
}

fn is_scene_file(rel: &str) -> bool {
    rel.ends_with(".scene.json") || rel == "scene.json" || rel.ends_with("/scene.json")
}

fn is_asset_file(rel: &str) -> bool {
    [
        ".atlas.json",
        ".msdf.json",
        ".rgba",
        ".png",
        ".wav",
        ".ogg",
        ".mpm",
        ".wgsl",
        ".spine.baked.json",
    ]
    .iter()
    .any(|ext| rel.ends_with(ext))
}

fn asset_kind(rel: &str) -> &'static str {
    if rel.ends_with(".atlas.json") {
        "atlas"
    } else if rel.ends_with(".msdf.json") {
        "font"
    } else if rel.ends_with(".spine.baked.json") {
        "spine"
    } else if rel.ends_with(".rgba") || rel.ends_with(".png") {
        "image"
    } else if rel.ends_with(".wav") || rel.ends_with(".ogg") {
        "audio"
    } else if rel.ends_with(".mpm") {
        "mesh"
    } else if rel.ends_with(".wgsl") {
        "shader"
    } else {
        "other"
    }
}
