//! Queries and overlap pairs over a rebuilt [`CollisionWorld`].
//!
//! Every result is deduplicated and sorted by `StableId`, so the order never
//! depends on bucket layout, insertion order or `hecs` archetypes.

use mp_core::circle::{aabb_circle_mtv, aabb_circle_overlaps};
use mp_core::{Aabb2d, Circle2d, Ray2d, RayHit2d, StableId, raycast_aabb, raycast_circle};

use super::grid::{cell_range, mark};
use super::{BITSET_WORDS, CELL_SIZE, CollisionWorld, Entry};

/// A raycast hit attributed to an entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityRayHit {
    /// Entity.
    pub entity: StableId,
    /// Hit.
    pub hit: RayHit2d,
}

/// Two overlapping colliders and the push that separates `a` from `b`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlapPair {
    /// Lower `StableId` of the pair.
    pub a: StableId,
    /// B.
    pub b: StableId,
    /// Minimum translation vector applied to `a` to separate it from `b`.
    pub mtv: [f32; 2],
    /// Is trigger.
    pub is_trigger: bool,
}

impl CollisionWorld {
    /// Entities whose collider contains `point` and matches `mask`.
    pub fn query_point(&self, point: [f32; 2], mask: u32, out: &mut Vec<StableId>) {
        out.clear();
        let probe = Aabb2d::new(point, point);
        let mut seen = [0u64; BITSET_WORDS];
        self.visit_aabb(&probe, &mut seen, |index| {
            let entry = &self.entries[index];
            if entry.layer & mask != 0 && contains(entry, point) {
                out.push(entry.id);
            }
        });
        out.sort_unstable();
    }

    /// Entities whose collider bounds overlap `query` and match `mask`.
    ///
    /// Circle colliders are matched by their bounding box, the same bounds
    /// every other query uses.
    pub fn query_aabb(&self, query: &Aabb2d, mask: u32, out: &mut Vec<StableId>) {
        out.clear();
        let mut seen = [0u64; BITSET_WORDS];
        self.visit_aabb(query, &mut seen, |index| {
            let entry = &self.entries[index];
            if entry.layer & mask != 0 && entry.bounds.overlaps(query) {
                out.push(entry.id);
            }
        });
        out.sort_unstable();
    }

    /// Entities whose collider overlaps `query` exactly and match `mask`.
    pub fn query_circle(&self, query: &Circle2d, mask: u32, out: &mut Vec<StableId>) {
        out.clear();
        let probe = Aabb2d::from_center_half(query.center, [query.radius, query.radius]);
        let mut seen = [0u64; BITSET_WORDS];
        self.visit_aabb(&probe, &mut seen, |index| {
            let entry = &self.entries[index];
            if entry.layer & mask == 0 {
                return;
            }
            let hit = match entry.as_circle() {
                Some(circle) => circle.overlaps(query),
                None => aabb_circle_overlaps(&entry.bounds, query),
            };
            if hit {
                out.push(entry.id);
            }
        });
        out.sort_unstable();
    }

    /// First hit along `ray` among colliders matching `mask`.
    ///
    /// Ties on `t` resolve to the lowest `StableId`.
    pub fn raycast(&self, ray: &Ray2d, mask: u32) -> Option<EntityRayHit> {
        let unit = ray.unit_dir()?;
        let mut best: Option<EntityRayHit> = None;
        let mut seen = [0u64; BITSET_WORDS];
        let mut steps = 0usize;
        let step_budget = self.len.max(1) * 2 + 8;
        let mut cx = cell_of(ray.origin[0]);
        let mut cy = cell_of(ray.origin[1]);
        let (step_x, step_y) = (sign(unit[0]), sign(unit[1]));
        let mut next_x = crossing(cx, step_x, ray.origin[0], unit[0]);
        let mut next_y = crossing(cy, step_y, ray.origin[1], unit[1]);
        let delta_x = if step_x == 0 {
            f32::INFINITY
        } else {
            (CELL_SIZE / unit[0]).abs()
        };
        let delta_y = if step_y == 0 {
            f32::INFINITY
        } else {
            (CELL_SIZE / unit[1]).abs()
        };
        loop {
            self.visit_cell(cx, cy, &mut seen, |index| {
                self.consider_ray(index, ray, mask, &mut best);
            });
            steps += 1;
            if steps > step_budget {
                // A ray crossing more cells than there are colliders is
                // cheaper as one linear scan.
                for index in 0..self.len {
                    if mark(&mut seen, index) {
                        self.consider_ray(index, ray, mask, &mut best);
                    }
                }
                break;
            }
            let advance_x = next_x <= next_y;
            let t = if advance_x { next_x } else { next_y };
            if t > ray.max_distance {
                break;
            }
            if advance_x {
                cx += step_x;
                next_x += delta_x;
            } else {
                cy += step_y;
                next_y += delta_y;
            }
            if cx.abs() > 1_000_000 || cy.abs() > 1_000_000 {
                break;
            }
        }
        self.visit_overflow(&mut seen, |index| {
            self.consider_ray(index, ray, mask, &mut best);
        });
        best
    }

    /// Every overlapping pair, sorted by `(a, b)` with `a < b`.
    ///
    /// Both colliders must accept each other:
    /// `a.layer & b.mask != 0 && b.layer & a.mask != 0`.
    pub fn overlap_pairs(&self, out: &mut Vec<OverlapPair>) {
        out.clear();
        for i in 0..self.len {
            let entry = self.entries[i];
            if entry.overflow {
                // Not in any bucket: compare against every later entry.
                for j in (i + 1)..self.len {
                    self.try_pair(i, j, out);
                }
                continue;
            }
            let mut seen = [0u64; BITSET_WORDS];
            let (cx0, cy0, cx1, cy1) = cell_range(&entry.bounds);
            for cy in cy0..=cy1 {
                for cx in cx0..=cx1 {
                    self.visit_cell(cx, cy, &mut seen, |index| {
                        if index > i {
                            self.try_pair(i, index, out);
                        }
                    });
                }
            }
            for slot in &self.overflow[..self.overflow_len] {
                let index = *slot as usize;
                if index > i && mark(&mut seen, index) {
                    self.try_pair(i, index, out);
                }
            }
        }
        out.sort_unstable_by_key(|pair| (pair.a, pair.b));
    }

    fn consider_ray(&self, index: usize, ray: &Ray2d, mask: u32, best: &mut Option<EntityRayHit>) {
        let entry = &self.entries[index];
        if entry.layer & mask == 0 {
            return;
        }
        let hit = match entry.as_circle() {
            Some(circle) => raycast_circle(ray, &circle),
            None => raycast_aabb(ray, &entry.bounds),
        };
        let Some(hit) = hit else {
            return;
        };
        let better = match best {
            None => true,
            Some(current) => {
                hit.t < current.hit.t - 1e-6
                    || ((hit.t - current.hit.t).abs() <= 1e-6 && entry.id < current.entity)
            }
        };
        if better {
            *best = Some(EntityRayHit {
                entity: entry.id,
                hit,
            });
        }
    }

    fn try_pair(&self, i: usize, j: usize, out: &mut Vec<OverlapPair>) {
        let a = &self.entries[i];
        let b = &self.entries[j];
        if a.layer & b.mask == 0 || b.layer & a.mask == 0 {
            return;
        }
        let Some(push) = separation(a, b) else {
            return;
        };
        // `rebuild` stores ascending ids, so `a` is normally the lower one.
        let (first, second, mtv) = if a.id <= b.id {
            (a.id, b.id, push)
        } else {
            (b.id, a.id, [-push[0], -push[1]])
        };
        out.push(OverlapPair {
            a: first,
            b: second,
            mtv,
            is_trigger: a.is_trigger || b.is_trigger,
        });
    }
}

/// Push applied to `a` that separates it from `b`.
fn separation(a: &Entry, b: &Entry) -> Option<[f32; 2]> {
    match (a.as_circle(), b.as_circle()) {
        (None, None) => a.bounds.mtv(&b.bounds),
        (Some(left), Some(right)) => left.mtv(&right),
        (None, Some(circle)) => {
            aabb_circle_mtv(&a.bounds, &circle).map(|push| [-push[0], -push[1]])
        }
        (Some(circle), None) => aabb_circle_mtv(&b.bounds, &circle),
    }
}

fn contains(entry: &Entry, point: [f32; 2]) -> bool {
    match entry.as_circle() {
        Some(circle) => {
            let dx = point[0] - circle.center[0];
            let dy = point[1] - circle.center[1];
            dx * dx + dy * dy <= circle.radius * circle.radius
        }
        None => {
            point[0] >= entry.bounds.min[0]
                && point[0] <= entry.bounds.max[0]
                && point[1] >= entry.bounds.min[1]
                && point[1] <= entry.bounds.max[1]
        }
    }
}

fn cell_of(value: f32) -> i32 {
    let scaled = (value / CELL_SIZE).floor();
    if !scaled.is_finite() {
        return 0;
    }
    scaled.clamp(-1_000_000.0, 1_000_000.0) as i32
}

fn sign(value: f32) -> i32 {
    if value > 0.0 {
        1
    } else if value < 0.0 {
        -1
    } else {
        0
    }
}

/// Ray parameter at which the ray leaves `cell` along one axis.
fn crossing(cell: i32, step: i32, origin: f32, dir: f32) -> f32 {
    if step == 0 || dir == 0.0 {
        return f32::INFINITY;
    }
    let boundary = if step > 0 {
        (cell as f32 + 1.0) * CELL_SIZE
    } else {
        cell as f32 * CELL_SIZE
    };
    let t = (boundary - origin) / dir;
    if t.is_finite() {
        t.max(0.0)
    } else {
        f32::INFINITY
    }
}
