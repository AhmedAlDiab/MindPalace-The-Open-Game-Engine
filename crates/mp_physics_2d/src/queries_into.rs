//! Allocation-free caller-buffer spatial and contact queries for [`PhysicsWorld2D`].

use crate::body::BodyId;
use crate::queries_geom::{point_in_body, ray_aabb, ray_body};
use crate::shape::finite2;
use crate::world::PhysicsWorld2D;

/// Single hit returned by [`PhysicsWorld2D::raycast_into`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RaycastHit2D {
    /// Body struck by the ray.
    pub body: BodyId,
    /// Distance along the normalized ray direction (`0.0..=max_dist`).
    pub distance: f32,
    /// World-space hit point.
    pub point: [f32; 2],
    /// Outward surface normal at the hit point.
    pub normal: [f32; 2],
}

/// Single hit returned by [`PhysicsWorld2D::sweep_into`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SweepHit2D {
    /// Body struck by the swept box.
    pub body: BodyId,
    /// Normalized time of impact (`0.0..=1.0`).
    pub toi: f32,
    /// Swept box center position at impact.
    pub point: [f32; 2],
    /// Outward hit normal opposing the sweep.
    pub normal: [f32; 2],
}

/// Per-body contact summary returned by [`PhysicsWorld2D::contacts_into`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContactEvent2D {
    /// Opposing body in the contact pair.
    pub other: BodyId,
    /// Contact normal oriented from the queried body toward `other`.
    pub normal: [f32; 2],
    /// World-space contact point.
    pub point: [f32; 2],
    /// Penetration depth in world units.
    pub penetration: f32,
    /// Accumulated normal impulse solved during the last step.
    pub normal_impulse: f32,
}

impl PhysicsWorld2D {
    /// Cast a ray and write hits into `out`, sorted by distance ascending then [`BodyId`].
    ///
    /// Performs zero heap allocations and skips bodies with `(body.layer & mask) == 0`.
    pub fn raycast_into(
        &self,
        origin: [f32; 2],
        dir: [f32; 2],
        max_dist: f32,
        mask: u32,
        out: &mut [RaycastHit2D],
    ) -> usize {
        if out.is_empty() || !finite2(origin) || !finite2(dir) || !max_dist.is_finite() {
            return 0;
        }
        if max_dist <= 0.0 {
            return 0;
        }
        let len = libm::hypotf(dir[0], dir[1]);
        if !len.is_finite() || len <= 1e-6 {
            return 0;
        }
        let n_dir = [dir[0] / len, dir[1] / len];
        let mut count = 0usize;
        for body in self.bodies_slice().iter().flatten() {
            if (body.layer & mask) == 0 {
                continue;
            }
            let Some((dist, normal)) = ray_body(origin, n_dir, max_dist, body) else {
                continue;
            };
            let hit = RaycastHit2D {
                body: body.id,
                distance: dist,
                point: [origin[0] + n_dir[0] * dist, origin[1] + n_dir[1] * dist],
                normal,
            };
            insert_ray_hit(out, &mut count, hit);
        }
        count
    }

    /// Write all bodies containing `point` into `out`, sorted by [`BodyId`] ascending.
    ///
    /// Performs zero heap allocations and skips bodies with `(body.layer & mask) == 0`.
    pub fn point_into(&self, point: [f32; 2], mask: u32, out: &mut [BodyId]) -> usize {
        if out.is_empty() || !finite2(point) {
            return 0;
        }
        let mut count = 0usize;
        for body in self.bodies_slice().iter().flatten() {
            if (body.layer & mask) == 0 || !point_in_body(point, body) {
                continue;
            }
            insert_body_id(out, &mut count, body.id);
        }
        count
    }

    /// Sweep an axis-aligned box by `delta` and write hits into `out`, sorted by `toi` then [`BodyId`].
    ///
    /// Performs zero heap allocations and skips bodies with `(body.layer & mask) == 0`.
    pub fn sweep_into(
        &self,
        origin: [f32; 2],
        half_extents: [f32; 2],
        delta: [f32; 2],
        mask: u32,
        out: &mut [SweepHit2D],
    ) -> usize {
        if out.is_empty()
            || !finite2(origin)
            || !finite2(half_extents)
            || !finite2(delta)
            || half_extents[0] < 0.0
            || half_extents[1] < 0.0
        {
            return 0;
        }
        let mut count = 0usize;
        for body in self.bodies_slice().iter().flatten() {
            if (body.layer & mask) == 0 {
                continue;
            }
            let aabb = body.shape.aabb(body.pos, body.rot);
            let min = [aabb.min[0] - half_extents[0], aabb.min[1] - half_extents[1]];
            let max = [aabb.max[0] + half_extents[0], aabb.max[1] + half_extents[1]];
            let Some((toi, normal)) = ray_aabb(origin, delta, 1.0, min, max) else {
                continue;
            };
            let hit = SweepHit2D {
                body: body.id,
                toi,
                point: [origin[0] + delta[0] * toi, origin[1] + delta[1] * toi],
                normal,
            };
            insert_sweep_hit(out, &mut count, hit);
        }
        count
    }

    /// Write all solved contacts involving `body` from the last step into `out`.
    ///
    /// Normals are oriented from `body` toward [`ContactEvent2D::other`].
    pub fn contacts_into(&self, body: BodyId, out: &mut [ContactEvent2D]) -> usize {
        if out.is_empty() {
            return 0;
        }
        let mut count = 0usize;
        for c in self.contacts() {
            if count >= out.len() {
                break;
            }
            if c.a == body {
                out[count] = ContactEvent2D {
                    other: c.b,
                    normal: c.normal,
                    point: c.point,
                    penetration: c.penetration,
                    normal_impulse: c.normal_impulse,
                };
                count += 1;
            } else if c.b == body {
                out[count] = ContactEvent2D {
                    other: c.a,
                    normal: [-c.normal[0], -c.normal[1]],
                    point: c.point,
                    penetration: c.penetration,
                    normal_impulse: c.normal_impulse,
                };
                count += 1;
            }
        }
        count
    }
}

fn insert_ray_hit(out: &mut [RaycastHit2D], count: &mut usize, hit: RaycastHit2D) {
    let key = (hit.distance, hit.body);
    let mut pos = (*count).min(out.len());
    while pos > 0 && (out[pos - 1].distance, out[pos - 1].body) > key {
        if pos < out.len() {
            out[pos] = out[pos - 1];
        }
        pos -= 1;
    }
    if pos < out.len() {
        out[pos] = hit;
        if *count < out.len() {
            *count += 1;
        }
    }
}

fn insert_sweep_hit(out: &mut [SweepHit2D], count: &mut usize, hit: SweepHit2D) {
    let key = (hit.toi, hit.body);
    let mut pos = (*count).min(out.len());
    while pos > 0 && (out[pos - 1].toi, out[pos - 1].body) > key {
        if pos < out.len() {
            out[pos] = out[pos - 1];
        }
        pos -= 1;
    }
    if pos < out.len() {
        out[pos] = hit;
        if *count < out.len() {
            *count += 1;
        }
    }
}

fn insert_body_id(out: &mut [BodyId], count: &mut usize, id: BodyId) {
    let mut pos = (*count).min(out.len());
    while pos > 0 && out[pos - 1] > id {
        if pos < out.len() {
            out[pos] = out[pos - 1];
        }
        pos -= 1;
    }
    if pos < out.len() {
        out[pos] = id;
        if *count < out.len() {
            *count += 1;
        }
    }
}

#[cfg(test)]
#[path = "queries_into_tests.rs"]
mod tests;
