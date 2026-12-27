//! Authored parent links and deterministic ID assignment shared with runtime.
use crate::{EntityDef, Scene, ValidationReport};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Maximum parent depth constant.
pub const MAX_PARENT_DEPTH: usize = 16;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
/// Parent.
pub struct Parent {
    /// Entity.
    pub entity: u64,
}

/// Validate hierarchy.
pub fn validate_hierarchy(scene: &Scene) -> Result<(), ValidationReport> {
    let mut report = ValidationReport::default();
    validate("scene", scene, &mut report);
    if report.is_ok() { Ok(()) } else { Err(report) }
}

/// Missing IDs use array order, skipping every explicitly authored ID.
pub fn assign_ids(entities: &[EntityDef]) -> Vec<u64> {
    let used: BTreeSet<u64> = entities.iter().filter_map(|entity| entity.id).collect();
    let mut next = 1_u64;
    entities
        .iter()
        .map(|entity| {
            if let Some(id) = entity.id {
                return id;
            }
            while used.contains(&next) {
                next = next.saturating_add(1);
            }
            let id = next;
            next = next.saturating_add(1);
            id
        })
        .collect()
}

/// IDs assigned across root entities plus best-effort expanded instances.
pub(crate) fn assigned_scene_ids(scene: &Scene) -> (Vec<u64>, Vec<(String, EntityDef)>) {
    let expanded = crate::prefabs::instance_entities_for_validation(scene);
    let all: Vec<&EntityDef> = scene
        .root_entities
        .iter()
        .chain(expanded.iter().map(|(_, entity)| entity))
        .collect();
    let used: BTreeSet<u64> = all.iter().filter_map(|entity| entity.id).collect();
    let mut next = 1_u64;
    let ids = all
        .iter()
        .map(|entity| {
            if let Some(id) = entity.id {
                return id;
            }
            while used.contains(&next) {
                next = next.saturating_add(1);
            }
            let id = next;
            next = next.saturating_add(1);
            id
        })
        .collect();
    (ids, expanded)
}

fn validate_parent(
    file: &str,
    path: &str,
    entity: &EntityDef,
    id: u64,
    definitions: &BTreeMap<u64, &EntityDef>,
    report: &mut ValidationReport,
) {
    let Some(parent) = entity.components.parent else {
        return;
    };
    if parent.entity == id {
        report.error(file, path, "PARENT_SELF", "an entity cannot parent itself");
        return;
    }
    if !definitions.contains_key(&parent.entity) {
        report.error(
            file,
            path,
            "PARENT_MISSING",
            format!("parent {} does not exist", parent.entity),
        );
        return;
    }
    let mut seen = [0_u64; MAX_PARENT_DEPTH + 1];
    seen[0] = id;
    let mut cursor = parent.entity;
    for depth in 1..=MAX_PARENT_DEPTH + 1 {
        if seen[..depth.min(seen.len())].contains(&cursor) {
            report.error(file, path, "PARENT_CYCLE", "parent links form a cycle");
            break;
        }
        if depth > MAX_PARENT_DEPTH {
            report.error(
                file,
                path,
                "PARENT_DEPTH",
                "parent hierarchy exceeds 16 links",
            );
            break;
        }
        seen[depth] = cursor;
        let Some(def) = definitions.get(&cursor) else {
            break;
        };
        let Some(next) = def.components.parent else {
            break;
        };
        cursor = next.entity;
    }
}

pub(crate) fn validate(file: &str, scene: &Scene, report: &mut ValidationReport) {
    let (ids, expanded) = assigned_scene_ids(scene);
    let definitions: BTreeMap<u64, &EntityDef> = ids
        .iter()
        .copied()
        .zip(
            scene
                .root_entities
                .iter()
                .chain(expanded.iter().map(|(_, entity)| entity)),
        )
        .collect();
    let root_len = scene.root_entities.len();
    for (index, entity) in scene.root_entities.iter().enumerate() {
        let path = format!("$.root_entities[{index}].components.Parent.entity");
        validate_parent(file, &path, entity, ids[index], &definitions, report);
    }
    for (offset, (row_path, entity)) in expanded.iter().enumerate() {
        let path = format!("{row_path}.components.Parent.entity");
        validate_parent(
            file,
            &path,
            entity,
            ids[root_len + offset],
            &definitions,
            report,
        );
    }
}
