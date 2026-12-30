//! Deterministic, zero-allocation Reverse-Z frustum and software occlusion culling.
//!
//! Uses Gribb–Hartmann plane extraction for Reverse-Z (`z_ndc ∈ [0, 1]`, near at
//! `1`, far at `0`) and a fixed `64 × 36` depth buffer (stack/inline array backed,
//! `0` heap allocations).

use mp_core::{Aabb3, Sphere3};

use crate::camera::Camera3D;

/// Occluder width constant.
pub const OCCLUDER_WIDTH: usize = 64;
/// Occluder height constant.
pub const OCCLUDER_HEIGHT: usize = 36;

/// Six normalized inward-facing frustum planes (`n·p + d >= 0` is inside).
#[derive(Clone, Copy, Debug)]
pub struct Frustum3D {
    /// `[left, right, bottom, top, near, far]`.
    pub planes: [[f32; 4]; 6],
}

impl Frustum3D {
    /// Extract planes from a column-major view-projection matrix using the
    /// Reverse-Z WebGPU/Vulkan clip volume (`-w <= x,y <= w`, `0 <= z <= w`).
    pub fn from_view_proj(m: [[f32; 4]; 4]) -> Self {
        let row = |r: usize| [m[0][r], m[1][r], m[2][r], m[3][r]];
        let r0 = row(0);
        let r1 = row(1);
        let r2 = row(2);
        let r3 = row(3);
        let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
        let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
        Self {
            planes: [
                normalize_plane(add(r3, r0)), // left:   x + w >= 0
                normalize_plane(sub(r3, r0)), // right:  w - x >= 0
                normalize_plane(add(r3, r1)), // bottom: y + w >= 0
                normalize_plane(sub(r3, r1)), // top:    w - y >= 0
                normalize_plane(sub(r3, r2)), // near (Reverse-Z: z <= w)
                normalize_plane(r2),          // far  (Reverse-Z: z >= 0)
            ],
        }
    }

    /// Extract frustum planes directly from `camera` and viewport `aspect`.
    pub fn from_camera(camera: &Camera3D, aspect: f32) -> Self {
        Self::from_view_proj(camera.view_projection(aspect))
    }
}

/// Conservative AABB-vs-frustum test (`true` if partially or wholly inside).
#[inline]
pub fn frustum_intersects_aabb(frustum: &Frustum3D, aabb: &Aabb3) -> bool {
    for p in &frustum.planes {
        let px = if p[0] >= 0.0 {
            aabb.max[0]
        } else {
            aabb.min[0]
        };
        let py = if p[1] >= 0.0 {
            aabb.max[1]
        } else {
            aabb.min[1]
        };
        let pz = if p[2] >= 0.0 {
            aabb.max[2]
        } else {
            aabb.min[2]
        };
        if p[0] * px + p[1] * py + p[2] * pz + p[3] < 0.0 {
            return false;
        }
    }
    true
}

/// Conservative sphere-vs-frustum test (`true` if partially or wholly inside).
#[inline]
pub fn frustum_intersects_sphere(frustum: &Frustum3D, sphere: &Sphere3) -> bool {
    for p in &frustum.planes {
        let dist =
            p[0] * sphere.center[0] + p[1] * sphere.center[1] + p[2] * sphere.center[2] + p[3];
        if dist < -sphere.radius {
            return false;
        }
    }
    true
}

/// Deterministic `64 × 36` software Reverse-Z depth occluder (`0` heap allocs).
/// Clear to `0.0` (far plane in Reverse-Z); closer surfaces write larger `z`.
#[derive(Clone, Debug)]
pub struct SoftwareOccluder3D {
    depth: [f32; OCCLUDER_WIDTH * OCCLUDER_HEIGHT],
}

impl Default for SoftwareOccluder3D {
    fn default() -> Self {
        Self::new()
    }
}

impl SoftwareOccluder3D {
    /// Construct a cleared Reverse-Z software occluder buffer.
    pub const fn new() -> Self {
        Self {
            depth: [0.0; OCCLUDER_WIDTH * OCCLUDER_HEIGHT],
        }
    }

    /// Clear all cells to the Reverse-Z far depth (`0.0`).
    pub fn clear(&mut self) {
        self.depth.fill(0.0);
    }

    /// Rasterize a conservative screen-space depth proxy for an opaque `aabb`
    /// using its **backmost** visible face depth so we never falsely occlude.
    pub fn rasterize_aabb(&mut self, vp: [[f32; 4]; 4], aabb: &Aabb3) {
        let Some((min_x, max_x, min_y, max_y, _max_z, min_z)) = project_aabb_rect(vp, aabb) else {
            return;
        };
        if min_z <= 0.0 || min_z >= 1.0 {
            return;
        }
        // Inset by 1 cell conservatively when wide enough to avoid silhouette leaks.
        let (x0, x1) = if max_x > min_x + 1 {
            (min_x + 1, max_x - 1)
        } else {
            return;
        };
        let (y0, y1) = if max_y > min_y + 1 {
            (min_y + 1, max_y - 1)
        } else {
            return;
        };
        for y in y0..=y1 {
            let row = y * OCCLUDER_WIDTH;
            for x in x0..=x1 {
                let cell = &mut self.depth[row + x];
                if min_z > *cell {
                    *cell = min_z;
                }
            }
        }
    }

    /// Returns `true` when `aabb` is fully behind already-rasterized occluders
    /// (Reverse-Z: `candidate_near_z < occluder_z` at every covered cell).
    pub fn is_occluded(&self, vp: [[f32; 4]; 4], aabb: &Aabb3) -> bool {
        let Some((min_x, max_x, min_y, max_y, max_z, _min_z)) = project_aabb_rect(vp, aabb) else {
            return false;
        };
        for y in min_y..=max_y {
            let row = y * OCCLUDER_WIDTH;
            for x in min_x..=max_x {
                if max_z >= self.depth[row + x] {
                    return false;
                }
            }
        }
        true
    }
}

fn project_aabb_rect(
    vp: [[f32; 4]; 4],
    aabb: &Aabb3,
) -> Option<(usize, usize, usize, usize, f32, f32)> {
    let corners = [
        [aabb.min[0], aabb.min[1], aabb.min[2]],
        [aabb.max[0], aabb.min[1], aabb.min[2]],
        [aabb.min[0], aabb.max[1], aabb.min[2]],
        [aabb.max[0], aabb.max[1], aabb.min[2]],
        [aabb.min[0], aabb.min[1], aabb.max[2]],
        [aabb.max[0], aabb.min[1], aabb.max[2]],
        [aabb.min[0], aabb.max[1], aabb.max[2]],
        [aabb.max[0], aabb.max[1], aabb.max[2]],
    ];
    let mut min_sx = f32::INFINITY;
    let mut max_sx = f32::NEG_INFINITY;
    let mut min_sy = f32::INFINITY;
    let mut max_sy = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    for c in corners {
        let clip_x = vp[0][0] * c[0] + vp[1][0] * c[1] + vp[2][0] * c[2] + vp[3][0];
        let clip_y = vp[0][1] * c[0] + vp[1][1] * c[1] + vp[2][1] * c[2] + vp[3][1];
        let clip_z = vp[0][2] * c[0] + vp[1][2] * c[1] + vp[2][2] * c[2] + vp[3][2];
        let clip_w = vp[0][3] * c[0] + vp[1][3] * c[1] + vp[2][3] * c[2] + vp[3][3];
        if clip_w <= 1e-4 {
            return None;
        }
        let inv_w = 1.0 / clip_w;
        let ndc_x = clip_x * inv_w;
        let ndc_y = clip_y * inv_w;
        let ndc_z = (clip_z * inv_w).clamp(0.0, 1.0);
        let sx = (ndc_x * 0.5 + 0.5) * (OCCLUDER_WIDTH as f32 - 1.0);
        let sy = (0.5 - ndc_y * 0.5) * (OCCLUDER_HEIGHT as f32 - 1.0);
        min_sx = min_sx.min(sx);
        max_sx = max_sx.max(sx);
        min_sy = min_sy.min(sy);
        max_sy = max_sy.max(sy);
        min_z = min_z.min(ndc_z);
        max_z = max_z.max(ndc_z);
    }
    if max_sx < 0.0
        || min_sx > (OCCLUDER_WIDTH - 1) as f32
        || max_sy < 0.0
        || min_sy > (OCCLUDER_HEIGHT - 1) as f32
    {
        return None;
    }
    let x0 = min_sx.clamp(0.0, (OCCLUDER_WIDTH - 1) as f32) as usize;
    let x1 = max_sx.clamp(0.0, (OCCLUDER_WIDTH - 1) as f32) as usize;
    let y0 = min_sy.clamp(0.0, (OCCLUDER_HEIGHT - 1) as f32) as usize;
    let y1 = max_sy.clamp(0.0, (OCCLUDER_HEIGHT - 1) as f32) as usize;
    Some((x0, x1, y0, y1, max_z, min_z))
}

fn normalize_plane(p: [f32; 4]) -> [f32; 4] {
    let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    if len <= 1e-8 {
        [0.0; 4]
    } else {
        let inv = 1.0 / len;
        [p[0] * inv, p[1] * inv, p[2] * inv, p[3] * inv]
    }
}
