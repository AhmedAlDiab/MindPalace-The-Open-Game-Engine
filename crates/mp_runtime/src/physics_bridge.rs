//! Deterministic scene-to-physics bridge linking [`Transform`] + [`Collider2d`] entities.

use std::collections::BTreeMap;

use mp_core::StableId;
use mp_schema::{Collider2d, ColliderShape2d, Transform};

use crate::GameApp;

/// Extracted collider description passed to a caller-supplied physics world adapter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneColliderDesc {
    /// Scene entity identifier.
    pub id: StableId,
    /// World-space `[x, y]` position from [`Transform`].
    pub position: [f32; 2],
    /// Rotation angle in radians from [`Transform`].
    pub rotation: f32,
    /// Shape definition from [`Collider2d`].
    pub shape: ColliderShape2d,
    /// Whether the collider acts as a sensor/trigger.
    pub is_sensor: bool,
    /// Whether the collider is treated as static.
    pub is_static: bool,
}

/// Deterministic bidirectional link table between scene [`StableId`] entities and physics body IDs.
#[derive(Clone, Debug)]
pub struct Physics2dBridge<B: Copy + Eq + Ord = u32> {
    entity_to_body: BTreeMap<StableId, B>,
    body_to_entity: BTreeMap<B, StableId>,
}

impl<B: Copy + Eq + Ord> Default for Physics2dBridge<B> {
    fn default() -> Self {
        Self::new()
    }
}

impl<B: Copy + Eq + Ord> Physics2dBridge<B> {
    /// Create an empty bridge.
    pub const fn new() -> Self {
        Self {
            entity_to_body: BTreeMap::new(),
            body_to_entity: BTreeMap::new(),
        }
    }

    /// Scan the scene in deterministic [`StableId`] order and register any entity
    /// carrying both [`Transform`] and [`Collider2d`] that is not yet linked.
    ///
    /// Returns the number of newly linked entities.
    pub fn sync_scene_colliders(
        &mut self,
        app: &GameApp,
        mut add_body: impl FnMut(SceneColliderDesc) -> Option<B>,
    ) -> usize {
        let mut added = 0usize;
        let ids: Vec<StableId> = app.world().ids().collect();
        for id in ids {
            if self.entity_to_body.contains_key(&id) {
                continue;
            }
            let (Ok(transform), Ok(collider)) = (
                app.world().get::<&Transform>(id),
                app.world().get::<&Collider2d>(id),
            ) else {
                continue;
            };
            let desc = SceneColliderDesc {
                id,
                position: [transform.x, transform.y],
                rotation: transform.rot,
                shape: collider.shape,
                is_sensor: collider.is_trigger,
                is_static: true,
            };
            if let Some(body) = add_body(desc) {
                self.entity_to_body.insert(id, body);
                self.body_to_entity.insert(body, id);
                added += 1;
            }
        }
        added
    }

    /// Explicitly link or replace a mapping between scene entity `id` and physics `body`.
    ///
    /// Returns `true` if the mapping was newly inserted (vs. replacing an existing one).
    pub fn link_dynamic(&mut self, id: StableId, body: B) -> bool {
        if let Some(prev_body) = self.entity_to_body.insert(id, body) {
            self.body_to_entity.remove(&prev_body);
        }
        if let Some(prev_id) = self.body_to_entity.insert(body, id) {
            if prev_id != id {
                self.entity_to_body.remove(&prev_id);
            }
            false
        } else {
            true
        }
    }

    /// Return the linked physics body ID for scene entity `id`, if any.
    pub fn body_for(&self, id: StableId) -> Option<B> {
        self.entity_to_body.get(&id).copied()
    }

    /// Return the linked scene entity [`StableId`] for physics `body`, if any.
    pub fn entity_for(&self, body: B) -> Option<StableId> {
        self.body_to_entity.get(&body).copied()
    }

    /// Copy solved body poses `(position, rotation)` back into entity [`Transform`]
    /// components in deterministic [`StableId`] order, skipping non-finite poses.
    ///
    /// Returns the number of transforms updated.
    pub fn write_back_transforms(
        &self,
        app: &mut GameApp,
        mut read_body: impl FnMut(B) -> Option<([f32; 2], f32)>,
    ) -> usize {
        let mut updated = 0usize;
        for (&id, &body) in &self.entity_to_body {
            let Some((pos, rot)) = read_body(body) else {
                continue;
            };
            if !pos[0].is_finite() || !pos[1].is_finite() || !rot.is_finite() {
                continue;
            }
            if app
                .update_component::<Transform, ()>(id, |t| {
                    t.x = pos[0];
                    t.y = pos[1];
                    t.rot = rot;
                })
                .is_some()
            {
                updated += 1;
            }
        }
        updated
    }
}

#[cfg(test)]
#[path = "physics_bridge_tests.rs"]
mod tests;
