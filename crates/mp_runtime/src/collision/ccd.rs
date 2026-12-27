//! Swept circle CCD and multi-bounce trajectory prediction over [`CollisionWorld`].

use mp_core::geom::{CircleSweepHit, sweep_circle_aabb, sweep_circle_circle};
use mp_core::{Aabb2d, Circle2d, StableId};

use super::{BITSET_WORDS, CollisionWorld};

/// Skin epsilon applied along the hit normal after each predicted bounce.
const BOUNCE_SKIN: f32 = 1e-3;

/// Swept circle impact attributed to an entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntitySweepHit {
    /// Entity.
    pub entity: StableId,
    /// Hit.
    pub hit: CircleSweepHit,
}

/// One vertex along a predicted multi-bounce trajectory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BouncePoint {
    /// Position.
    pub position: [f32; 2],
    /// Normal.
    pub normal: [f32; 2],
    /// Entity.
    pub entity: Option<StableId>,
    /// Remaining distance.
    pub remaining_distance: f32,
}

impl CollisionWorld {
    /// First impact of `moving` travelling at `vel` over `0..=max_t`.
    /// Equal-`t` ties resolve deterministically to the lowest [`StableId`].
    pub fn sweep_circle(
        &self,
        moving: Circle2d,
        vel: [f32; 2],
        max_t: f32,
        mask: u32,
        ignore: Option<StableId>,
    ) -> Option<EntitySweepHit> {
        if !moving.center[0].is_finite()
            || !moving.center[1].is_finite()
            || !moving.radius.is_finite()
            || moving.radius <= 0.0
            || !vel[0].is_finite()
            || !vel[1].is_finite()
            || !max_t.is_finite()
            || max_t < 0.0
        {
            return None;
        }
        let end_x = moving.center[0] + vel[0] * max_t;
        let end_y = moving.center[1] + vel[1] * max_t;
        let r = moving.radius;
        let swept = Aabb2d::new(
            [
                moving.center[0].min(end_x) - r,
                moving.center[1].min(end_y) - r,
            ],
            [
                moving.center[0].max(end_x) + r,
                moving.center[1].max(end_y) + r,
            ],
        );

        let mut best: Option<EntitySweepHit> = None;
        let mut seen = [0u64; BITSET_WORDS];
        let mut consider = |index: usize| {
            let entry = &self.entries[index];
            if entry.layer & mask == 0 || ignore == Some(entry.id) {
                return;
            }
            let hit = match entry.as_circle() {
                Some(c) => sweep_circle_circle(moving, vel, max_t, c),
                None => sweep_circle_aabb(moving, vel, max_t, &entry.bounds),
            };
            if let Some(hit) = hit {
                let replace = match best {
                    None => true,
                    Some(prev) => {
                        hit.t < prev.hit.t - 1e-6
                            || ((hit.t - prev.hit.t).abs() <= 1e-6 && entry.id < prev.entity)
                    }
                };
                if replace {
                    best = Some(EntitySweepHit {
                        entity: entry.id,
                        hit,
                    });
                }
            }
        };
        self.visit_aabb(&swept, &mut seen, &mut consider);
        self.visit_overflow(&mut seen, &mut consider);
        best
    }

    /// Predict up to `max_bounces` reflections of a circle travelling along `dir`.
    /// Writes hit/endpoint vertices into `out` and returns the count written.
    #[allow(clippy::too_many_arguments)]
    pub fn predict_bounce_path(
        &self,
        start: Circle2d,
        dir: [f32; 2],
        max_dist: f32,
        max_bounces: usize,
        mask: u32,
        ignore: Option<StableId>,
        out: &mut [BouncePoint],
    ) -> usize {
        if out.is_empty()
            || !start.center[0].is_finite()
            || !start.center[1].is_finite()
            || !start.radius.is_finite()
            || start.radius <= 0.0
            || !dir[0].is_finite()
            || !dir[1].is_finite()
            || !max_dist.is_finite()
            || max_dist <= 0.0
        {
            return 0;
        }
        let len_sq = dir[0] * dir[0] + dir[1] * dir[1];
        if !len_sq.is_finite() || len_sq <= 1e-12 {
            return 0;
        }
        let inv = len_sq.sqrt().recip();
        let (mut cur_pos, mut cur_dir, mut remaining) =
            (start.center, [dir[0] * inv, dir[1] * inv], max_dist);
        let mut written = 0usize;

        for bounce in 0..=max_bounces {
            if written >= out.len() || remaining <= 1e-4 {
                break;
            }
            let moving = Circle2d::new(cur_pos, start.radius);
            match self.sweep_circle(moving, cur_dir, remaining, mask, ignore) {
                Some(hit) => {
                    let next_rem = (remaining - hit.hit.t).max(0.0);
                    out[written] = BouncePoint {
                        position: hit.hit.center,
                        normal: hit.hit.normal,
                        entity: Some(hit.entity),
                        remaining_distance: next_rem,
                    };
                    written += 1;
                    // Guard against degenerate corner traps where t == 0 repeats.
                    if bounce >= max_bounces || next_rem <= 1e-4 || hit.hit.t <= 1e-5 && bounce > 0
                    {
                        break;
                    }
                    let dot = cur_dir[0] * hit.hit.normal[0] + cur_dir[1] * hit.hit.normal[1];
                    let rx = cur_dir[0] - 2.0 * dot * hit.hit.normal[0];
                    let ry = cur_dir[1] - 2.0 * dot * hit.hit.normal[1];
                    let rlen_sq = rx * rx + ry * ry;
                    if !rlen_sq.is_finite() || rlen_sq <= 1e-12 {
                        break;
                    }
                    let rinv = rlen_sq.sqrt().recip();
                    cur_dir = [rx * rinv, ry * rinv];
                    cur_pos = [
                        hit.hit.center[0] + hit.hit.normal[0] * BOUNCE_SKIN,
                        hit.hit.center[1] + hit.hit.normal[1] * BOUNCE_SKIN,
                    ];
                    remaining = (next_rem - BOUNCE_SKIN).max(0.0);
                }
                None => {
                    out[written] = BouncePoint {
                        position: [
                            cur_pos[0] + cur_dir[0] * remaining,
                            cur_pos[1] + cur_dir[1] * remaining,
                        ],
                        normal: [0.0, 0.0],
                        entity: None,
                        remaining_distance: 0.0,
                    };
                    written += 1;
                    break;
                }
            }
        }
        written
    }
}
