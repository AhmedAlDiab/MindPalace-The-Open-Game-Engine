//! Zero-allocation hybrid 2D+3D scene queries on [`GameApp`].

use mp_core::StableId;
use mp_schema::{Camera3DComponent, Mesh3D, Visible};

use crate::GameApp;

impl GameApp {
    /// Return the scene's active hybrid [`Camera3DComponent`], if any entity
    /// carries one. Iterates in deterministic [`StableId`] order with zero
    /// heap allocations.
    pub fn active_camera_3d(&self) -> Option<Camera3DComponent> {
        for id in self.world.ids() {
            if let Ok(cam) = self.world.get::<&Camera3DComponent>(id) {
                return Some((*cam).clone());
            }
        }
        None
    }

    /// Visit every entity carrying a [`Mesh3D`] component in deterministic
    /// ascending [`StableId`] order, skipping entities marked `Visible(false)`.
    ///
    /// Performs zero heap allocations.
    pub fn for_each_mesh_3d(&self, mut f: impl FnMut(StableId, &Mesh3D)) {
        for id in self.world.ids() {
            if self.world.get::<&Visible>(id).is_ok_and(|v| !v.0) {
                continue;
            }
            if let Ok(mesh) = self.world.get::<&Mesh3D>(id) {
                f(id, &mesh);
            }
        }
    }
}
