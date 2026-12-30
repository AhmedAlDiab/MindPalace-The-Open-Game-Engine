//! Deterministic, zero-allocation (after warmup) 3D BVH broadphase.
//!
//! Uses a flat array-backed binary tree, longest-axis splits with
//! `f32::total_cmp` + `(centroid, id)` tie-breaking, and iterative fixed-stack
//! traversal. No `HashMap`/`HashSet` iteration is ever performed.

use crate::aabb3::{Aabb3, Ray3, RayHit3, ray_aabb, ray_aabb_distance};

const MAX_LEAF_SIZE: usize = 4;
const TRAVERSAL_STACK_CAP: usize = 64;
const MAX_TREE_DEPTH: usize = TRAVERSAL_STACK_CAP - 3;
const NONE_NODE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, Default)]
struct Bvh3Node {
    bounds: Aabb3,
    left: u32,
    right: u32,
    start: u32,
    count: u32,
}

impl Bvh3Node {
    #[inline]
    fn is_leaf(&self) -> bool {
        self.count > 0
    }
}

#[derive(Clone, Copy, Debug)]
struct BuildTask {
    node_idx: usize,
    start: usize,
    end: usize,
    depth: usize,
}

/// Flat, reusable binary bounding volume hierarchy over `(id, Aabb3)` items.
#[derive(Clone, Debug, Default)]
pub struct Bvh3 {
    nodes: Vec<Bvh3Node>,
    order: Vec<u32>,
    work_centroids: Vec<[f32; 3]>,
    build_stack: Vec<BuildTask>,
}

impl Bvh3 {
    /// Creates an empty BVH.
    pub const fn new() -> Self {
        Self {
            nodes: Vec::new(),
            order: Vec::new(),
            work_centroids: Vec::new(),
            build_stack: Vec::new(),
        }
    }

    /// Returns `true` when the BVH contains no items.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Returns the number of nodes in the built tree.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Returns the bounding box of the root node, if non-empty.
    pub fn root_bounds(&self) -> Option<Aabb3> {
        self.nodes.first().map(|n| n.bounds)
    }

    /// Rebuilds the BVH in place from `items`, reusing all internal capacities
    /// so repeated calls with <= warmed item count perform zero heap allocations.
    ///
    /// Invalid (non-finite / inverted) AABBs are skipped deterministically.
    pub fn rebuild(&mut self, items: &[(u32, Aabb3)]) {
        self.nodes.clear();
        self.order.clear();
        self.work_centroids.clear();
        self.build_stack.clear();

        for (idx, &(_, bounds)) in items.iter().enumerate() {
            if bounds.is_valid() {
                self.order.push(idx as u32);
            }
            self.work_centroids.push(bounds.center());
        }
        if self.order.is_empty() {
            return;
        }
        // Canonical initial order guarantees identical trees for shuffled inputs.
        self.order.sort_unstable_by(|&a, &b| {
            let id_a = items[a as usize].0;
            let id_b = items[b as usize].0;
            id_a.cmp(&id_b).then_with(|| a.cmp(&b))
        });

        let root_bounds = range_bounds(&self.order, 0, self.order.len(), items);
        self.nodes.push(Bvh3Node {
            bounds: root_bounds,
            left: NONE_NODE,
            right: NONE_NODE,
            start: 0,
            count: 0,
        });
        self.build_stack.push(BuildTask {
            node_idx: 0,
            start: 0,
            end: self.order.len(),
            depth: 0,
        });

        while let Some(task) = self.build_stack.pop() {
            let count = task.end - task.start;
            if count <= MAX_LEAF_SIZE || task.depth >= MAX_TREE_DEPTH {
                let node = &mut self.nodes[task.node_idx];
                node.start = u32::try_from(task.start).expect("BVH start fits in u32");
                node.count = u32::try_from(count).expect("BVH count fits in u32");
                continue;
            }
            let axis = self.nodes[task.node_idx].bounds.longest_axis();
            let centroids = &self.work_centroids;
            self.order[task.start..task.end].sort_unstable_by(|&a, &b| {
                centroids[a as usize][axis]
                    .total_cmp(&centroids[b as usize][axis])
                    .then_with(|| items[a as usize].0.cmp(&items[b as usize].0))
                    .then_with(|| a.cmp(&b))
            });
            let mid = task.start + count / 2;
            let left_bounds = range_bounds(&self.order, task.start, mid, items);
            let right_bounds = range_bounds(&self.order, mid, task.end, items);
            let left_idx = self.nodes.len() as u32;
            self.nodes.push(Bvh3Node {
                bounds: left_bounds,
                left: NONE_NODE,
                right: NONE_NODE,
                start: 0,
                count: 0,
            });
            let right_idx = self.nodes.len() as u32;
            self.nodes.push(Bvh3Node {
                bounds: right_bounds,
                left: NONE_NODE,
                right: NONE_NODE,
                start: 0,
                count: 0,
            });
            let node = &mut self.nodes[task.node_idx];
            node.left = left_idx;
            node.right = right_idx;
            self.build_stack.push(BuildTask {
                node_idx: right_idx as usize,
                start: mid,
                end: task.end,
                depth: task.depth + 1,
            });
            self.build_stack.push(BuildTask {
                node_idx: left_idx as usize,
                start: task.start,
                end: mid,
                depth: task.depth + 1,
            });
        }
    }

    /// Appends every overlapping item `id` into `out` (reusing its capacity),
    /// sorted ascending by `id` for deterministic output.
    pub fn query_aabb(&self, query: &Aabb3, items: &[(u32, Aabb3)], out: &mut Vec<u32>) {
        out.clear();
        if self.nodes.is_empty() || !query.is_valid() {
            return;
        }
        let mut stack = [0u32; TRAVERSAL_STACK_CAP];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if !node.bounds.intersects(query) {
                continue;
            }
            if node.is_leaf() {
                let start = node.start as usize;
                let end = start + node.count as usize;
                for &item_idx in &self.order[start..end] {
                    let (id, ref bounds) = items[item_idx as usize];
                    if bounds.intersects(query) {
                        out.push(id);
                    }
                }
            } else {
                debug_assert!(sp + 2 <= TRAVERSAL_STACK_CAP);
                if sp + 2 <= TRAVERSAL_STACK_CAP {
                    stack[sp] = node.right;
                    stack[sp + 1] = node.left;
                    sp += 2;
                }
            }
        }
        out.sort_unstable();
    }

    /// Returns the closest hit `(id, RayHit3)` along `ray`. Ties break
    /// deterministically by smallest `t` (`f32::total_cmp`), then lowest `id`.
    pub fn raycast(&self, ray: &Ray3, items: &[(u32, Aabb3)]) -> Option<(u32, RayHit3)> {
        let unit = ray.unit_dir()?;
        let mut best: Option<(u32, RayHit3)> = None;
        let mut best_t = ray.max_distance;
        self.visit_ray_leaves(ray.origin, unit, &mut best_t, |item_idx, max_t| {
            let (id, ref bounds) = items[item_idx as usize];
            let local_ray = Ray3 {
                origin: ray.origin,
                dir: unit,
                max_distance: *max_t,
            };
            let Some(hit) = ray_aabb(&local_ray, bounds) else {
                return;
            };
            let is_better = match best {
                None => true,
                Some((best_id, best_hit)) => match hit.t.total_cmp(&best_hit.t) {
                    core::cmp::Ordering::Less => true,
                    core::cmp::Ordering::Equal => id < best_id,
                    core::cmp::Ordering::Greater => false,
                },
            };
            if is_better {
                *max_t = hit.t;
                best = Some((id, hit));
            }
        });
        best
    }

    /// Visits every leaf item index whose node AABB intersects `ray` within
    /// the shrinking distance `best_t`. Allocates nothing.
    pub(crate) fn visit_ray_leaves(
        &self,
        origin: [f32; 3],
        unit: [f32; 3],
        best_t: &mut f32,
        mut on_item: impl FnMut(u32, &mut f32),
    ) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = [0u32; TRAVERSAL_STACK_CAP];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if ray_aabb_distance(origin, unit, *best_t, &node.bounds).is_none() {
                continue;
            }
            if node.is_leaf() {
                let start = node.start as usize;
                let end = start + node.count as usize;
                for &item_idx in &self.order[start..end] {
                    on_item(item_idx, best_t);
                }
                continue;
            }
            let left = node.left;
            let right = node.right;
            let dl = ray_aabb_distance(origin, unit, *best_t, &self.nodes[left as usize].bounds);
            let dr = ray_aabb_distance(origin, unit, *best_t, &self.nodes[right as usize].bounds);
            match (dl, dr) {
                (Some(tl), Some(tr)) if sp + 2 <= TRAVERSAL_STACK_CAP => {
                    if tl.total_cmp(&tr).is_le() {
                        stack[sp] = right;
                        stack[sp + 1] = left;
                    } else {
                        stack[sp] = left;
                        stack[sp + 1] = right;
                    }
                    sp += 2;
                }
                (Some(_), None) => {
                    stack[sp] = left;
                    sp += 1;
                }
                (None, Some(_)) => {
                    stack[sp] = right;
                    sp += 1;
                }
                _ => {}
            }
        }
    }
}

fn range_bounds(order: &[u32], start: usize, end: usize, items: &[(u32, Aabb3)]) -> Aabb3 {
    let mut bounds = items[order[start] as usize].1;
    for &idx in &order[start + 1..end] {
        bounds = bounds.union(&items[idx as usize].1);
    }
    bounds
}
