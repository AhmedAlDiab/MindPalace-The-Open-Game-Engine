//! Fixed-capacity zero-allocation BFS, A*, flood-fill, and connected components.

use super::heap::{HEAP_NONE, indexed_pop, indexed_push_or_decrease};

/// Weighted directed neighbor edge yielded to [`astar_path`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeighborEdge {
    /// Node.
    pub node: usize,
    /// Cost.
    pub cost: u32,
}

impl NeighborEdge {
    /// Create a new instance.
    pub const fn new(node: usize, cost: u32) -> Self {
        Self { node, cost }
    }
}

/// Reusable generation-stamped scratch buffers for graph/grid searches.
///
/// Resets are O(1) until the generation counter reaches `u32::MAX`, at which
/// point the generation arrays are cleared and the counter resets to `1`.
pub struct GridSearchScratch<const MAX_NODES: usize> {
    visited_gen: [u32; MAX_NODES],
    closed_gen: [u32; MAX_NODES],
    came_from: [u32; MAX_NODES],
    g_score: [u32; MAX_NODES],
    queue: [u32; MAX_NODES],
    heap: [(u32, u32, u32); MAX_NODES],
    heap_pos: [u32; MAX_NODES],
    generation: u32,
}

impl<const MAX_NODES: usize> Default for GridSearchScratch<MAX_NODES> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const MAX_NODES: usize> core::fmt::Debug for GridSearchScratch<MAX_NODES> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("GridSearchScratch")
            .field("max_nodes", &MAX_NODES)
            .field("generation", &self.generation)
            .finish()
    }
}

impl<const MAX_NODES: usize> GridSearchScratch<MAX_NODES> {
    /// Create a new instance.
    pub const fn new() -> Self {
        Self {
            visited_gen: [0; MAX_NODES],
            closed_gen: [0; MAX_NODES],
            came_from: [0; MAX_NODES],
            g_score: [0; MAX_NODES],
            queue: [0; MAX_NODES],
            heap: [(0, 0, 0); MAX_NODES],
            heap_pos: [HEAP_NONE; MAX_NODES],
            generation: 0,
        }
    }

    fn next_gen(&mut self) -> u32 {
        if self.generation == u32::MAX {
            self.visited_gen.fill(0);
            self.closed_gen.fill(0);
            self.heap_pos.fill(HEAP_NONE);
            self.generation = 1;
        } else {
            self.generation += 1;
        }
        self.generation
    }
}

fn reconstruct_mapped<T>(
    came_from: &[u32],
    start: usize,
    goal: usize,
    out: &mut [T],
    mut map: impl FnMut(usize) -> T,
) -> Option<usize> {
    let mut len = 0usize;
    let mut cur = goal;
    loop {
        if len >= out.len() {
            return None;
        }
        out[len] = map(cur);
        len += 1;
        if cur == start {
            break;
        }
        cur = came_from[cur] as usize;
    }
    out[..len].reverse();
    Some(len)
}

fn reconstruct_path(
    came_from: &[u32],
    start: usize,
    goal: usize,
    out: &mut [usize],
) -> Option<usize> {
    reconstruct_mapped(came_from, start, goal, out, |n| n)
}

/// Deterministic BFS flood-fill starting from `start`, writing visited nodes to `out`.
pub fn flood_fill<const N: usize>(
    scratch: &mut GridSearchScratch<N>,
    start: usize,
    node_count: usize,
    mut neighbors_fn: impl FnMut(usize, &mut dyn FnMut(usize)),
    out: &mut [usize],
) -> usize {
    let limit = node_count.min(N);
    if start >= limit || out.is_empty() {
        return 0;
    }
    let stamp = scratch.next_gen();
    let (mut head, mut tail, mut written) = (0usize, 0usize, 0usize);
    scratch.visited_gen[start] = stamp;
    scratch.queue[tail] = start as u32;
    tail += 1;
    while head < tail {
        let cur = scratch.queue[head] as usize;
        head += 1;
        if written < out.len() {
            out[written] = cur;
            written += 1;
        }
        neighbors_fn(cur, &mut |next| {
            if next < limit && scratch.visited_gen[next] != stamp && tail < N {
                scratch.visited_gen[next] = stamp;
                scratch.queue[tail] = next as u32;
                tail += 1;
            }
        });
    }
    written
}

/// Label all open connected components `1..=count` in `labels` (`0` = blocked).
pub fn connected_components<const N: usize>(
    scratch: &mut GridSearchScratch<N>,
    node_count: usize,
    mut is_open: impl FnMut(usize) -> bool,
    mut neighbors_fn: impl FnMut(usize, &mut dyn FnMut(usize)),
    labels: &mut [u32],
) -> u32 {
    let limit = node_count.min(N).min(labels.len());
    labels[..limit].fill(0);
    let stamp = scratch.next_gen();
    let mut comp = 0u32;
    for seed in 0..limit {
        if scratch.visited_gen[seed] == stamp || !is_open(seed) {
            continue;
        }
        comp = comp.saturating_add(1);
        let (mut head, mut tail) = (0usize, 0usize);
        scratch.visited_gen[seed] = stamp;
        labels[seed] = comp;
        scratch.queue[tail] = seed as u32;
        tail += 1;
        while head < tail {
            let cur = scratch.queue[head] as usize;
            head += 1;
            neighbors_fn(cur, &mut |next| {
                if next < limit && scratch.visited_gen[next] != stamp && is_open(next) && tail < N {
                    scratch.visited_gen[next] = stamp;
                    labels[next] = comp;
                    scratch.queue[tail] = next as u32;
                    tail += 1;
                }
            });
        }
    }
    comp
}

/// Shortest unweighted path via BFS. Returns path length written to `out_path`.
pub fn bfs_path<const N: usize>(
    scratch: &mut GridSearchScratch<N>,
    start: usize,
    goal: usize,
    node_count: usize,
    mut neighbors_fn: impl FnMut(usize, &mut dyn FnMut(usize)),
    out_path: &mut [usize],
) -> Option<usize> {
    let limit = node_count.min(N);
    if start >= limit || goal >= limit {
        return None;
    }
    if start == goal {
        if out_path.is_empty() {
            return None;
        }
        out_path[0] = start;
        return Some(1);
    }
    let stamp = scratch.next_gen();
    let (mut head, mut tail) = (0usize, 0usize);
    scratch.visited_gen[start] = stamp;
    scratch.came_from[start] = start as u32;
    scratch.queue[tail] = start as u32;
    tail += 1;
    while head < tail {
        let cur = scratch.queue[head] as usize;
        head += 1;
        let mut found = false;
        neighbors_fn(cur, &mut |next| {
            if !found && next < limit && scratch.visited_gen[next] != stamp && tail < N {
                scratch.visited_gen[next] = stamp;
                scratch.came_from[next] = cur as u32;
                if next == goal {
                    found = true;
                } else {
                    scratch.queue[tail] = next as u32;
                    tail += 1;
                }
            }
        });
        if found {
            return reconstruct_path(&scratch.came_from, start, goal, out_path);
        }
    }
    None
}

/// Shortest weighted path via A* with deterministic `(f, g, node)` tie-breaking,
/// mapping reconstructed node indices directly into `out`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn astar_path_mapped<const N: usize, T>(
    scratch: &mut GridSearchScratch<N>,
    start: usize,
    goal: usize,
    node_count: usize,
    mut neighbors_fn: impl FnMut(usize, &mut dyn FnMut(NeighborEdge)),
    mut heuristic_fn: impl FnMut(usize) -> u32,
    out_path: &mut [T],
    mut map: impl FnMut(usize) -> T,
) -> Option<(usize, u32)> {
    let limit = node_count.min(N);
    if start >= limit || goal >= limit {
        return None;
    }
    if start == goal {
        return (!out_path.is_empty()).then(|| {
            out_path[0] = map(start);
            (1, 0)
        });
    }
    let stamp = scratch.next_gen();
    let mut heap_len = 0usize;
    scratch.visited_gen[start] = stamp;
    scratch.heap_pos[start] = HEAP_NONE;
    scratch.g_score[start] = 0;
    scratch.came_from[start] = start as u32;
    indexed_push_or_decrease(
        &mut scratch.heap,
        &mut scratch.heap_pos,
        &mut heap_len,
        (heuristic_fn(start), 0, start as u32),
    );
    let mut result = None;
    while let Some((_, g, cur_u32)) =
        indexed_pop(&mut scratch.heap, &mut scratch.heap_pos, &mut heap_len)
    {
        let cur = cur_u32 as usize;
        if scratch.closed_gen[cur] == stamp {
            continue;
        }
        if cur == goal {
            result = reconstruct_mapped(&scratch.came_from, start, goal, out_path, &mut map)
                .map(|len| (len, g));
            break;
        }
        scratch.closed_gen[cur] = stamp;
        neighbors_fn(cur, &mut |edge| {
            let next = edge.node;
            if next >= limit || scratch.closed_gen[next] == stamp {
                return;
            }
            let tentative_g = g.saturating_add(edge.cost);
            let first_visit = scratch.visited_gen[next] != stamp;
            if first_visit || tentative_g < scratch.g_score[next] {
                if first_visit {
                    scratch.heap_pos[next] = HEAP_NONE;
                }
                scratch.visited_gen[next] = stamp;
                scratch.g_score[next] = tentative_g;
                scratch.came_from[next] = cur_u32;
                let f = tentative_g.saturating_add(heuristic_fn(next));
                let item = (f, tentative_g, next as u32);
                indexed_push_or_decrease(
                    &mut scratch.heap,
                    &mut scratch.heap_pos,
                    &mut heap_len,
                    item,
                );
            }
        });
    }
    for &(_, _, n) in &scratch.heap[..heap_len] {
        scratch.heap_pos[n as usize] = HEAP_NONE;
    }
    result
}

/// Shortest weighted path via A* with deterministic `(f, g, node)` tie-breaking.
/// Returns `(path_len, total_cost)` written into `out_path`.
pub fn astar_path<const N: usize>(
    scratch: &mut GridSearchScratch<N>,
    start: usize,
    goal: usize,
    node_count: usize,
    neighbors_fn: impl FnMut(usize, &mut dyn FnMut(NeighborEdge)),
    heuristic_fn: impl FnMut(usize) -> u32,
    out_path: &mut [usize],
) -> Option<(usize, u32)> {
    astar_path_mapped(
        scratch,
        start,
        goal,
        node_count,
        neighbors_fn,
        heuristic_fn,
        out_path,
        |n| n,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_wraparound_clears_stale_visits() {
        let mut s = GridSearchScratch::<8>::new();
        s.generation = u32::MAX;
        s.visited_gen[2] = u32::MAX;
        s.closed_gen[2] = u32::MAX;
        let mut out = [0usize; 8];
        assert_eq!(flood_fill(&mut s, 2, 4, |_, _| {}, &mut out), 1);
        assert_eq!((out[0], s.generation, s.closed_gen[2]), (2, 1, 0));
    }
}
