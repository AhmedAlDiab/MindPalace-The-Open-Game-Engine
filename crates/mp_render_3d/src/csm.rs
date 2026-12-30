//! Cascaded shadow map (CSM) PSSM split and texel-snapped ortho matrix math.

use crate::camera::{
    Camera3D, IDENTITY, Mat4, Projection3D, look_at, mat_mul, orthographic_standard_z,
};
use crate::lights::{CsmConfig, MAX_CSM_CASCADES};

/// Computed CSM cascade matrices and view-space far split distances.
#[derive(Clone, Copy, Debug)]
pub struct CsmCascades {
    /// View proj.
    pub view_proj: [Mat4; MAX_CSM_CASCADES],
    /// Splits.
    pub splits: [f32; MAX_CSM_CASCADES],
    /// Count.
    pub count: u32,
}

/// Compute PSSM cascade split distances (`lambda = 0` uniform, `1` logarithmic).
pub fn compute_cascade_splits(
    near: f32,
    shadow_distance: f32,
    csm: &CsmConfig,
) -> [f32; MAX_CSM_CASCADES] {
    if let Some(custom) = csm.custom_splits {
        return custom;
    }
    let count = csm.cascade_count.clamp(1, MAX_CSM_CASCADES as u32) as usize;
    let n = near.max(0.05);
    let f = shadow_distance.max(n + 1.0);
    let lambda = csm.split_lambda.clamp(0.0, 1.0);
    let mut splits = [f; MAX_CSM_CASCADES];
    for (i, slot) in splits.iter_mut().enumerate().take(count) {
        let p = (i + 1) as f32 / count as f32;
        let log_split = n * (f / n).powf(p);
        let uni_split = n + (f - n) * p;
        *slot = lambda * log_split + (1.0 - lambda) * uni_split;
    }
    splits
}

/// Shared effective cascade resolution clamped to the backend's 2×2 atlas limit.
#[inline]
pub fn effective_cascade_resolution(max_dim: u32, requested: u32) -> u32 {
    requested.clamp(64, max_dim.max(128) / 2)
}

/// Compute bounding-sphere texel-snapped Standard-Z ortho matrices for each cascade.
pub fn compute_cascades(
    camera: &Camera3D,
    aspect: f32,
    light_dir: [f32; 3],
    csm: &CsmConfig,
) -> CsmCascades {
    let res = effective_cascade_resolution(u32::MAX, csm.cascade_resolution) as f32;
    compute_cascades_with_resolution(camera, aspect, light_dir, csm, res)
}

/// Compute bounding-sphere texel-snapped Standard-Z ortho matrices using an explicit
/// effective cascade resolution (matching [`effective_cascade_resolution`]).
pub fn compute_cascades_with_resolution(
    camera: &Camera3D,
    aspect: f32,
    light_dir: [f32; 3],
    csm: &CsmConfig,
    res: f32,
) -> CsmCascades {
    let count = csm.cascade_count.clamp(1, MAX_CSM_CASCADES as u32);
    let splits = compute_cascade_splits(camera.near, csm.shadow_distance, csm);
    let res = res.max(64.0);
    let dir = norm3(light_dir, [0.0, -1.0, 0.0]);
    let up = if dir[1].abs() > 0.95 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };

    let fwd = camera.forward();
    let right = norm3(cross3(fwd, camera.up), [1.0, 0.0, 0.0]);
    let cam_up = norm3(cross3(right, fwd), [0.0, 1.0, 0.0]);
    let aspect = if aspect.is_finite() && aspect > 1e-4 {
        aspect
    } else {
        1.0
    };

    let mut view_proj = [IDENTITY; MAX_CSM_CASCADES];
    let mut prev_dist = camera.near.max(0.05);

    for (c, vp_slot) in view_proj.iter_mut().enumerate().take(count as usize) {
        let far_dist = splits[c].max(prev_dist + 0.1);
        let (hn, hf, wn, wf) = match camera.projection {
            Projection3D::Perspective { fov_y_radians } => {
                let tan_h = (fov_y_radians.clamp(0.05, 3.0) * 0.5).tan();
                (
                    prev_dist * tan_h,
                    far_dist * tan_h,
                    prev_dist * tan_h * aspect,
                    far_dist * tan_h * aspect,
                )
            }
            Projection3D::Orthographic { half_height } => {
                let hh = half_height.max(0.1);
                (hh, hh, hh * aspect, hh * aspect)
            }
        };
        let nc = add3(camera.eye, mul3(fwd, prev_dist));
        let fc = add3(camera.eye, mul3(fwd, far_dist));
        let corners = [
            add3(nc, add3(mul3(right, -wn), mul3(cam_up, -hn))),
            add3(nc, add3(mul3(right, wn), mul3(cam_up, -hn))),
            add3(nc, add3(mul3(right, -wn), mul3(cam_up, hn))),
            add3(nc, add3(mul3(right, wn), mul3(cam_up, hn))),
            add3(fc, add3(mul3(right, -wf), mul3(cam_up, -hf))),
            add3(fc, add3(mul3(right, wf), mul3(cam_up, -hf))),
            add3(fc, add3(mul3(right, -wf), mul3(cam_up, hf))),
            add3(fc, add3(mul3(right, wf), mul3(cam_up, hf))),
        ];
        let mut center = [0.0_f32; 3];
        for p in &corners {
            center = add3(center, *p);
        }
        center = mul3(center, 1.0 / 8.0);
        let mut radius = 0.0_f32;
        for p in &corners {
            let d = sub3(*p, center);
            radius = radius.max(dot3(d, d).sqrt());
        }
        let radius = ((radius * 16.0).ceil() / 16.0).max(1.0);
        let depth_pad = radius.max(30.0);
        let eye = sub3(center, mul3(dir, radius + depth_pad));
        let light_view = look_at(eye, center, up);

        // Snap cascade center in light space to texel boundaries to stop swimming.
        let texel = (radius * 2.0) / res;
        let lc = [
            light_view[0][0] * center[0]
                + light_view[1][0] * center[1]
                + light_view[2][0] * center[2]
                + light_view[3][0],
            light_view[0][1] * center[0]
                + light_view[1][1] * center[1]
                + light_view[2][1] * center[2]
                + light_view[3][1],
        ];
        let mut snapped_view = light_view;
        snapped_view[3][0] += (lc[0] / texel).floor() * texel - lc[0];
        snapped_view[3][1] += (lc[1] / texel).floor() * texel - lc[1];

        let light_proj = orthographic_standard_z(
            -radius,
            radius,
            -radius,
            radius,
            0.1,
            (radius + depth_pad) * 2.0,
        );
        *vp_slot = mat_mul(&light_proj, &snapped_view);
        prev_dist = far_dist;
    }

    CsmCascades {
        view_proj,
        splits,
        count,
    }
}

fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm3(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let l2 = dot3(v, v);
    if l2 > 1e-12 && l2.is_finite() {
        mul3(v, l2.sqrt().recip())
    } else {
        fallback
    }
}
