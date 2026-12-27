//! Zero-allocation CPU morph-target blending paired with `Mesh3D::upload`.

use crate::mesh::Vertex3D;

/// Maximum morph targets constant.
pub const MAX_MORPH_TARGETS: usize = 8;

/// Position and normal deltas for one morph target.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MorphTarget3D {
    /// Position deltas.
    pub position_deltas: Vec<[f32; 3]>,
    /// Normal deltas.
    pub normal_deltas: Vec<[f32; 3]>,
}

/// Reusable morph blending scratch state (0 heap allocs after warmup).
#[derive(Clone, Debug, Default)]
pub struct MorphState3D {
    /// Weights.
    pub weights: [f32; MAX_MORPH_TARGETS],
    /// Scratch vertices.
    pub scratch_vertices: Vec<Vertex3D>,
}

impl MorphState3D {
    /// Pre-allocate scratch vertex buffer matching `vertex_count`.
    pub fn with_capacity(vertex_count: usize) -> Self {
        Self {
            weights: [0.0; MAX_MORPH_TARGETS],
            scratch_vertices: Vec::with_capacity(vertex_count),
        }
    }
}

/// Blend `targets` weighted by `weights` onto `base_vertices`, storing the
/// result into `scratch` with zero heap allocations once warmed.
pub fn apply_morph_weights(
    base_vertices: &[Vertex3D],
    targets: &[MorphTarget3D],
    weights: &[f32],
    scratch: &mut Vec<Vertex3D>,
) {
    scratch.clear();
    scratch.extend_from_slice(base_vertices);
    let t_count = targets.len().min(weights.len()).min(MAX_MORPH_TARGETS);
    for ti in 0..t_count {
        let w = weights[ti];
        if w.abs() <= 1e-6 {
            continue;
        }
        let target = &targets[ti];
        let v_count = scratch
            .len()
            .min(target.position_deltas.len())
            .min(target.normal_deltas.len());
        for (vi, v) in scratch.iter_mut().enumerate().take(v_count) {
            let dp = target.position_deltas[vi];
            let dn = target.normal_deltas[vi];
            v.position[0] += dp[0] * w;
            v.position[1] += dp[1] * w;
            v.position[2] += dp[2] * w;
            v.normal[0] += dn[0] * w;
            v.normal[1] += dn[1] * w;
            v.normal[2] += dn[2] * w;
        }
    }
    // Re-normalize blended normals deterministically.
    for v in scratch.iter_mut() {
        let len_sq =
            v.normal[0] * v.normal[0] + v.normal[1] * v.normal[1] + v.normal[2] * v.normal[2];
        if len_sq > 1e-12 {
            let inv = 1.0 / len_sq.sqrt();
            v.normal[0] *= inv;
            v.normal[1] *= inv;
            v.normal[2] *= inv;
        }
    }
}
