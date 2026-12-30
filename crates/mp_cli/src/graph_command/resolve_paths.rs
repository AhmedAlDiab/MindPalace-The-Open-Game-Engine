//! Path and candidate resolution helpers for `mp graph`.

use std::collections::BTreeSet;

use crate::graph_command::model::GraphEdge;
use crate::graph_command::resolve::NameIndex;
use crate::graph_command::scan::ScannedProject;

const MAX_CANDIDATES: usize = 4;

pub(super) fn resolve_cross_lang_ref(edge: &mut GraphEdge, idx: &NameIndex<'_>) {
    let key = edge.target.as_str();
    let mut cands: Vec<&str> = Vec::new();
    if let Some(v) = idx.entities_by_name.get(key) {
        cands.extend(v.iter().copied());
    }
    if let Some(v) = idx.prefabs_by_name.get(key) {
        cands.extend(v.iter().copied());
    }
    if let Some(v) = idx.assets_by_key.get(key) {
        cands.extend(v.iter().copied());
    }
    if let Some(scene_id) = idx.scenes_by_path.get(key) {
        cands.push(*scene_id);
    }
    cands.sort_unstable();
    cands.dedup();
    match cands.len() {
        1 => {
            edge.to = Some(cands[0].to_owned());
            edge.confidence = "verified".to_owned();
        }
        0 => {
            edge.confidence = "unknown".to_owned();
        }
        _ => {
            edge.to = None;
            edge.confidence = "unknown".to_owned();
            edge.candidates = Some(
                cands
                    .into_iter()
                    .take(MAX_CANDIDATES)
                    .map(str::to_owned)
                    .collect(),
            );
        }
    }
}

pub(super) fn apply_candidates(
    edge: &mut GraphEdge,
    raw: Option<&Vec<&str>>,
    hit_conf: &str,
) -> bool {
    let Some(list) = raw else {
        return false;
    };
    let mut uniq = list.clone();
    uniq.sort_unstable();
    uniq.dedup();
    match uniq.len() {
        0 => false,
        1 => {
            edge.to = Some(uniq[0].to_owned());
            edge.confidence = hit_conf.to_owned();
            true
        }
        _ => {
            edge.to = None;
            edge.confidence = "unknown".to_owned();
            edge.candidates = Some(
                uniq.into_iter()
                    .take(MAX_CANDIDATES)
                    .map(str::to_owned)
                    .collect(),
            );
            true
        }
    }
}

pub(super) fn resolve_rust_mod(
    file: &str,
    mod_name: &str,
    files: &BTreeSet<&str>,
) -> Option<String> {
    let dir = file.rsplit_once('/').map_or(".", |(d, _)| d);
    let prefix = if dir == "." {
        String::new()
    } else {
        format!("{dir}/")
    };
    let stem = file.rsplit_once('/').map_or(file, |(_, f)| f);
    let sub_base = if matches!(stem, "lib.rs" | "main.rs" | "mod.rs") {
        prefix
    } else {
        format!("{prefix}{}/", stem.trim_end_matches(".rs"))
    };
    [
        format!("{sub_base}{mod_name}.rs"),
        format!("{sub_base}{mod_name}/mod.rs"),
    ]
    .into_iter()
    .find(|cand| files.contains(cand.as_str()))
}

pub(super) fn resolve_rust_use(
    file: &str,
    path: &str,
    files: &BTreeSet<&str>,
    crate_names: &BTreeSet<&str>,
    project: &ScannedProject,
) -> Option<String> {
    let mut segs: Vec<&str> = path.split("::").collect();
    if segs.is_empty() {
        return None;
    }
    let root = segs[0];
    let base_dir = if root == "crate" {
        segs.remove(0);
        find_crate_dir(file, project).map(|d| {
            if d == "." {
                "src".to_owned()
            } else {
                format!("{d}/src")
            }
        })?
    } else if root == "self" {
        segs.remove(0);
        file.rsplit_once('/')
            .map_or(".".to_owned(), |(d, _)| d.to_owned())
    } else if root == "super" {
        segs.remove(0);
        let dir = file.rsplit_once('/').map_or(".", |(d, _)| d);
        dir.rsplit_once('/')
            .map_or(".".to_owned(), |(p, _)| p.to_owned())
    } else if crate_names.contains(root) {
        segs.remove(0);
        let d = project.crates.get(root)?;
        if d == "." {
            "src".to_owned()
        } else {
            format!("{d}/src")
        }
    } else {
        return None;
    };
    for len in (1..=segs.len()).rev() {
        let joined = segs[..len].join("/");
        let prefix = if base_dir == "." {
            joined
        } else {
            format!("{base_dir}/{joined}")
        };
        for cand in [format!("{prefix}.rs"), format!("{prefix}/mod.rs")] {
            if files.contains(cand.as_str()) {
                return Some(cand);
            }
        }
    }
    None
}

fn find_crate_dir<'a>(file: &str, project: &'a ScannedProject) -> Option<&'a str> {
    project
        .crates
        .values()
        .map(String::as_str)
        .filter(|d| *d == "." || file.starts_with(&format!("{d}/")))
        .max_by_key(|d| d.len())
}
