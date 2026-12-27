//! Fixed-array LOD chain and deterministic screen-coverage selection.

use crate::camera::{Camera3D, Projection3D};
use crate::mesh::MeshSlice3D;

/// Maximum level of detail levels constant.
pub const MAX_LOD_LEVELS: usize = 4;

/// Fixed-capacity LOD chain (`LOD 0` highest detail -> `LOD N-1` lowest detail).
#[derive(Clone, Copy, Debug)]
pub struct LodChain3D {
    levels: [Option<MeshSlice3D>; MAX_LOD_LEVELS],
    /// Maximum allowed projected pixel error before moving to the previous LOD.
    thresholds_px: [f32; MAX_LOD_LEVELS],
    len: usize,
}

impl LodChain3D {
    /// Build a chain from up to `MAX_LOD_LEVELS` `(mesh, screen_error_px)` entries.
    pub fn from_slice(entries: &[(MeshSlice3D, f32)]) -> Self {
        let mut levels = [None; MAX_LOD_LEVELS];
        let mut thresholds_px = [0.0; MAX_LOD_LEVELS];
        let len = entries.len().min(MAX_LOD_LEVELS);
        for i in 0..len {
            levels[i] = Some(entries[i].0);
            thresholds_px[i] = entries[i].1.max(0.0);
        }
        Self {
            levels,
            thresholds_px,
            len,
        }
    }

    /// Return the number of items.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Level.
    pub const fn level(&self, index: usize) -> Option<MeshSlice3D> {
        if index < self.len {
            self.levels[index]
        } else {
            None
        }
    }
}

/// Select the coarsest LOD whose projected screen diameter fits `thresholds_px`.
pub fn select_lod(
    chain: &LodChain3D,
    camera: &Camera3D,
    center: [f32; 3],
    radius: f32,
    viewport_height: f32,
) -> Option<MeshSlice3D> {
    if chain.len == 0 {
        return None;
    }
    let dx = center[0] - camera.eye[0];
    let dy = center[1] - camera.eye[1];
    let dz = center[2] - camera.eye[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(camera.near);
    let projected_px = match camera.projection {
        Projection3D::Perspective { fov_y_radians } => {
            let tan_half = (fov_y_radians * 0.5).tan().max(1e-4);
            (radius / (dist * tan_half)) * viewport_height
        }
        Projection3D::Orthographic { half_height } => {
            (radius / half_height.max(1e-4)) * viewport_height * 0.5
        }
    };
    let mut chosen = 0usize;
    for (i, &threshold) in chain
        .thresholds_px
        .iter()
        .enumerate()
        .take(chain.len)
        .skip(1)
    {
        if projected_px <= threshold {
            chosen = i;
        } else {
            break;
        }
    }
    chain.levels[chosen]
}
