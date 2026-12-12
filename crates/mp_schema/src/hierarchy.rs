//! Authored parent links and deterministic ID assignment shared with runtime.
use crate::{EntityDef, Scene, ValidationReport};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_PARENT_DEPTH: usize = 16;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Parent {
    pub entity: u64,
}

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

pub(crate) fn validate(file: &str, scene: &Scene, report: &mut ValidationReport) {
    let ids = assign_ids(&scene.root_entities);
    let definitions: BTreeMap<_, _> = ids.iter().copied().zip(&scene.root_entities).collect();
    for (index, entity) in scene.root_entities.iter().enumerate() {
        let Some(parent) = entity.components.parent else {
            continue;
        };
        let path = format!("$.root_entities[{index}].components.Parent.entity");
        if parent.entity == ids[index] {
            report.error(file, path, "PARENT_SELF", "an entity cannot parent itself");
            continue;
        }
        if !definitions.contains_key(&parent.entity) {
            report.error(
                file,
                path,
                "PARENT_MISSING",
                format!("parent {} does not exist", parent.entity),
            );
            continue;
        }
        let mut seen = [0_u64; MAX_PARENT_DEPTH + 1];
        seen[0] = ids[index];
        let mut cursor = parent.entity;
        for depth in 1..=MAX_PARENT_DEPTH + 1 {
            if seen[..depth.min(seen.len())].contains(&cursor) {
                report.error(
                    file,
                    path.clone(),
                    "PARENT_CYCLE",
                    "parent links form a cycle",
                );
                break;
            }
            if depth > MAX_PARENT_DEPTH {
                report.error(
                    file,
                    path.clone(),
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
}
