//! Zero-allocation 2D crowd separation steering and lane/waypoint flow helpers.

use mp_core::{Aabb2d, StableId};

use super::{BITSET_WORDS, CollisionWorld};

/// Parameters controlling crowd separation forces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeparationConfig {
    /// Desired separation.
    pub desired_separation: f32,
    /// Maximum force.
    pub max_force: f32,
    /// Weight.
    pub weight: f32,
}

impl Default for SeparationConfig {
    fn default() -> Self {
        Self {
            desired_separation: 48.0,
            max_force: 200.0,
            weight: 1.0,
        }
    }
}

/// Parameters controlling lane/waypoint path-following steering.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaypointFlowConfig {
    /// Lane radius.
    pub lane_radius: f32,
    /// Lookahead.
    pub lookahead: f32,
    /// Maximum speed.
    pub max_speed: f32,
    /// Maximum force.
    pub max_force: f32,
    /// Whether loop path is enabled.
    pub loop_path: bool,
}

impl Default for WaypointFlowConfig {
    fn default() -> Self {
        Self {
            lane_radius: 24.0,
            lookahead: 64.0,
            max_speed: 240.0,
            max_force: 300.0,
            loop_path: false,
        }
    }
}

fn clamp_mag(v: [f32; 2], max_len: f32) -> [f32; 2] {
    let cap = max_len.max(0.0);
    if !cap.is_finite() || cap == 0.0 || !v[0].is_finite() || !v[1].is_finite() {
        return [0.0, 0.0];
    }
    let len_sq = v[0] * v[0] + v[1] * v[1];
    if !len_sq.is_finite() || len_sq <= cap * cap {
        return v;
    }
    let inv = cap / len_sq.sqrt();
    [v[0] * inv, v[1] * inv]
}

fn coincident_push(self_id: StableId, other_id: StableId) -> [f32; 2] {
    // Deterministic non-zero opposite unit pushes derived from StableId ordering.
    let sign = if self_id < other_id { -1.0 } else { 1.0 };
    let mix = self_id.raw().wrapping_add(other_id.raw());
    let angle = (mix % 360) as f32 * (core::f32::consts::PI / 180.0);
    let (s, c) = mp_core::sin_cos_rad(angle);
    [c * sign, s * sign]
}

impl CollisionWorld {
    /// Compute a zero-allocation crowd separation steering force away from neighbors.
    ///
    /// Coincident entity positions (`dist_sq <= 1e-10`) yield a deterministic non-zero
    /// unit push derived from `StableId` ordering rather than `NaN`.
    pub fn separation_force(
        &self,
        self_id: StableId,
        pos: [f32; 2],
        mask: u32,
        cfg: SeparationConfig,
    ) -> [f32; 2] {
        if !pos[0].is_finite()
            || !pos[1].is_finite()
            || !cfg.desired_separation.is_finite()
            || cfg.desired_separation <= 0.0
            || !cfg.weight.is_finite()
            || cfg.weight <= 0.0
            || !cfg.max_force.is_finite()
            || cfg.max_force <= 0.0
        {
            return [0.0, 0.0];
        }
        let r = cfg.desired_separation;
        let r_sq = r * r;
        let probe = Aabb2d::from_center_half(pos, [r, r]);
        let mut sum = [0.0_f32, 0.0_f32];
        let mut count = 0u32;
        let mut seen = [0u64; BITSET_WORDS];
        let self_layer = self.entries[..self.len]
            .iter()
            .find(|e| e.id == self_id)
            .map(|e| e.layer);
        let mut visit = |index: usize| {
            let entry = &self.entries[index];
            if entry.id == self_id
                || entry.layer & mask == 0
                || self_layer.is_some_and(|layer| layer & entry.mask == 0)
            {
                return;
            }
            let dx = pos[0] - entry.center[0];
            let dy = pos[1] - entry.center[1];
            let dist_sq = dx * dx + dy * dy;
            if !dist_sq.is_finite() || dist_sq >= r_sq {
                return;
            }
            let (nx, ny, strength) = if dist_sq <= 1e-10 {
                let p = coincident_push(self_id, entry.id);
                (p[0], p[1], 1.0)
            } else {
                let dist = dist_sq.sqrt();
                (dx / dist, dy / dist, (r - dist) / r)
            };
            sum[0] += nx * strength;
            sum[1] += ny * strength;
            count += 1;
        };
        self.visit_aabb(&probe, &mut seen, &mut visit);
        self.visit_overflow(&mut seen, &mut visit);
        if count == 0 {
            return [0.0, 0.0];
        }
        let inv = cfg.weight / count as f32;
        clamp_mag(
            [sum[0] * inv * cfg.max_force, sum[1] * inv * cfg.max_force],
            cfg.max_force,
        )
    }
}

/// Compute lane-following steering force and active segment index along `waypoints`.
/// Returns `([0.0, 0.0], 0)` for `< 2` waypoints or non-finite inputs.
pub fn lane_flow_steering(
    pos: [f32; 2],
    vel: [f32; 2],
    waypoints: &[[f32; 2]],
    cfg: WaypointFlowConfig,
) -> ([f32; 2], usize) {
    let n = waypoints.len();
    if n < 2
        || !pos[0].is_finite()
        || !pos[1].is_finite()
        || !vel[0].is_finite()
        || !vel[1].is_finite()
        || !cfg.lane_radius.is_finite()
        || !cfg.lookahead.is_finite()
        || !cfg.max_speed.is_finite()
        || !cfg.max_force.is_finite()
        || cfg.max_speed <= 0.0
        || cfg.max_force <= 0.0
    {
        return ([0.0, 0.0], 0);
    }

    let seg_count = if cfg.loop_path { n } else { n - 1 };
    let mut best_seg = 0usize;
    let mut best_dist_sq = f32::INFINITY;
    let mut best_proj = waypoints[0];
    let mut best_dir = [1.0_f32, 0.0_f32];

    for i in 0..seg_count {
        let a = waypoints[i];
        let b = waypoints[(i + 1) % n];
        if !a[0].is_finite() || !a[1].is_finite() || !b[0].is_finite() || !b[1].is_finite() {
            continue;
        }
        let (sx, sy) = (b[0] - a[0], b[1] - a[1]);
        let seg_len_sq = sx * sx + sy * sy;
        if seg_len_sq <= 1e-12 {
            continue;
        }
        let t = (((pos[0] - a[0]) * sx + (pos[1] - a[1]) * sy) / seg_len_sq).clamp(0.0, 1.0);
        let proj = [a[0] + sx * t, a[1] + sy * t];
        let (dx, dy) = (pos[0] - proj[0], pos[1] - proj[1]);
        let d_sq = dx * dx + dy * dy;
        if d_sq < best_dist_sq {
            let inv_len = seg_len_sq.sqrt().recip();
            best_dist_sq = d_sq;
            best_seg = i;
            best_proj = proj;
            best_dir = [sx * inv_len, sy * inv_len];
        }
    }

    if !best_dist_sq.is_finite() {
        return ([0.0, 0.0], 0);
    }
    let lookahead = cfg.lookahead.max(0.0);
    let target = [
        best_proj[0] + best_dir[0] * lookahead,
        best_proj[1] + best_dir[1] * lookahead,
    ];
    let (tx, ty) = (target[0] - pos[0], target[1] - pos[1]);
    let t_len_sq = tx * tx + ty * ty;
    let desired = if t_len_sq > 1e-12 {
        let inv = cfg.max_speed / t_len_sq.sqrt();
        [tx * inv, ty * inv]
    } else {
        [best_dir[0] * cfg.max_speed, best_dir[1] * cfg.max_speed]
    };
    let steer = [desired[0] - vel[0], desired[1] - vel[1]];
    (clamp_mag(steer, cfg.max_force), best_seg)
}
