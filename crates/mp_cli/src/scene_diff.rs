//! Entity-aware `.scene.json` diff for `mp diff`.

use std::collections::BTreeMap;

use mp_runtime::state_diff::diff_values;
use mp_schema::Scene;
use serde_json::{Value, json};

/// Result of comparing two parsed [`Scene`] documents keyed by entity `id`/`name`.
#[derive(Debug, Clone)]
pub(crate) struct SceneDiff {
    pub(crate) added: Vec<String>,
    pub(crate) removed: Vec<String>,
    pub(crate) modified: Vec<(String, usize)>,
}

impl SceneDiff {
    /// Returns `true` when no entities were added, removed, or modified.
    pub(crate) fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.modified.is_empty()
    }

    /// Total number of entity-level changes.
    pub(crate) fn total(&self) -> usize {
        self.added.len() + self.removed.len() + self.modified.len()
    }

    /// Render a deterministic JSON payload for `mp diff --json`.
    pub(crate) fn to_json(&self, left: &str, right: &str) -> Value {
        let modified: Vec<Value> = self
            .modified
            .iter()
            .map(|(key, count)| json!({ "entity": key, "changed_fields": count }))
            .collect();
        json!({
            "ok": self.is_empty(),
            "mode": "scene",
            "left": left,
            "right": right,
            "total": self.total(),
            "added": self.added,
            "removed": self.removed,
            "modified": modified,
        })
    }

    /// Print a concise human-readable summary.
    pub(crate) fn print_text(&self) {
        println!(
            "scene diff: {} added, {} removed, {} modified",
            self.added.len(),
            self.removed.len(),
            self.modified.len()
        );
        for key in &self.added {
            println!("  + {key}");
        }
        for key in &self.removed {
            println!("  - {key}");
        }
        for (key, count) in &self.modified {
            println!("  ~ {key} ({count} field(s) changed)");
        }
    }
}

/// If both JSON texts parse as [`Scene`], return an entity-aware [`SceneDiff`].
pub(crate) fn try_diff_scenes(left: &str, right: &str, limit: usize) -> Option<SceneDiff> {
    let a: Scene = serde_json::from_str(left).ok()?;
    let b: Scene = serde_json::from_str(right).ok()?;
    let map_a = entity_map(&a);
    let map_b = entity_map(&b);
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut modified = Vec::new();

    for key in map_a.keys() {
        if !map_b.contains_key(key) {
            removed.push(key.clone());
        }
    }
    for (key, val_b) in &map_b {
        match map_a.get(key) {
            None => added.push(key.clone()),
            Some(val_a) => {
                let diff = diff_values(val_a, val_b, limit.max(1));
                if !diff.is_empty() {
                    modified.push((key.clone(), diff.total));
                }
            }
        }
    }
    Some(SceneDiff {
        added,
        removed,
        modified,
    })
}

fn entity_map(scene: &Scene) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    for entity in &scene.root_entities {
        let key = entity
            .name
            .as_deref()
            .filter(|n| !n.is_empty())
            .map_or_else(
                || format!("id:{}", entity.id.unwrap_or(0)),
                ToOwned::to_owned,
            );
        if let Ok(val) = serde_json::to_value(entity) {
            map.insert(key, val);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_diff_reports_added_removed_and_modified_entities() {
        let a = r#"{"version":1,"name":"s","canvas":{"width":64,"height":64},"root_entities":[{"id":1,"name":"hero","components":{"Transform":{"x":0.0,"y":0.0}}},{"id":2,"name":"old","components":{}}]}"#;
        let b = r#"{"version":1,"name":"s","canvas":{"width":64,"height":64},"root_entities":[{"id":1,"name":"hero","components":{"Transform":{"x":10.0,"y":0.0}}},{"id":3,"name":"new","components":{}}]}"#;
        let diff = try_diff_scenes(a, b, 16).expect("scene diff");
        assert_eq!(diff.added, vec!["new"]);
        assert_eq!(diff.removed, vec!["old"]);
        assert_eq!(diff.modified.len(), 1);
        assert_eq!(diff.modified[0].0, "hero");
        assert!(diff.modified[0].1 >= 1);
    }
}
