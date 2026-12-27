//! Fixed-capacity directed graph/DAG helpers and deterministic pulse router.

use super::heap::{heap_pop, heap_push};

/// Directed edge metadata returned by [`FixedGraph::neighbors`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphEdge {
    /// To.
    pub to: u16,
    /// Weight.
    pub weight: u32,
    /// Delay.
    pub delay: u16,
}

/// Fixed-capacity directed graph with FIFO adjacency lists and zero allocations.
pub struct FixedGraph<const MAX_NODES: usize, const MAX_EDGES: usize> {
    head: [i32; MAX_NODES],
    tail: [i32; MAX_NODES],
    edge_to: [u16; MAX_EDGES],
    edge_next: [i32; MAX_EDGES],
    edge_weight: [u32; MAX_EDGES],
    edge_delay: [u16; MAX_EDGES],
    node_count: usize,
    edge_count: usize,
}

impl<const MAX_NODES: usize, const MAX_EDGES: usize> Default for FixedGraph<MAX_NODES, MAX_EDGES> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const MAX_NODES: usize, const MAX_EDGES: usize> FixedGraph<MAX_NODES, MAX_EDGES> {
    /// Create a new instance.
    pub const fn new() -> Self {
        Self {
            head: [-1; MAX_NODES],
            tail: [-1; MAX_NODES],
            edge_to: [0; MAX_EDGES],
            edge_next: [-1; MAX_EDGES],
            edge_weight: [0; MAX_EDGES],
            edge_delay: [0; MAX_EDGES],
            node_count: 0,
            edge_count: 0,
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.head[..self.node_count].fill(-1);
        self.tail[..self.node_count].fill(-1);
        self.node_count = 0;
        self.edge_count = 0;
    }

    /// Node count.
    pub fn node_count(&self) -> usize {
        self.node_count
    }

    /// Edge count.
    pub fn edge_count(&self) -> usize {
        self.edge_count
    }

    /// Add node.
    pub fn add_node(&mut self) -> Option<usize> {
        if self.node_count >= MAX_NODES || self.node_count > u16::MAX as usize {
            return None;
        }
        let id = self.node_count;
        self.head[id] = -1;
        self.tail[id] = -1;
        self.node_count += 1;
        Some(id)
    }

    /// Add edge.
    pub fn add_edge(&mut self, from: usize, to: usize, weight: u32, delay: u16) -> Option<usize> {
        if from >= self.node_count || to >= self.node_count || self.edge_count >= MAX_EDGES {
            return None;
        }
        let idx = self.edge_count;
        self.edge_to[idx] = to as u16;
        self.edge_next[idx] = -1;
        self.edge_weight[idx] = weight;
        self.edge_delay[idx] = delay;
        if self.tail[from] < 0 {
            self.head[from] = idx as i32;
        } else {
            self.edge_next[self.tail[from] as usize] = idx as i32;
        }
        self.tail[from] = idx as i32;
        self.edge_count += 1;
        Some(idx)
    }

    /// Write outgoing edges of `node` in insertion order into `out`.
    pub fn neighbors(&self, node: usize, out: &mut [GraphEdge]) -> usize {
        if node >= self.node_count || out.is_empty() {
            return 0;
        }
        let (mut cur, mut written) = (self.head[node], 0usize);
        while cur >= 0 && written < out.len() {
            let idx = cur as usize;
            out[written] = GraphEdge {
                to: self.edge_to[idx],
                weight: self.edge_weight[idx],
                delay: self.edge_delay[idx],
            };
            written += 1;
            cur = self.edge_next[idx];
        }
        written
    }

    /// Visit outgoing edges of `node` without copying to a caller buffer.
    pub fn for_each_edge(&self, node: usize, mut f: impl FnMut(GraphEdge)) {
        if node >= self.node_count {
            return;
        }
        let mut cur = self.head[node];
        while cur >= 0 {
            let idx = cur as usize;
            f(GraphEdge {
                to: self.edge_to[idx],
                weight: self.edge_weight[idx],
                delay: self.edge_delay[idx],
            });
            cur = self.edge_next[idx];
        }
    }

    /// Deterministic Kahn's topological sort (lowest node index first).
    /// Returns `None` on cycles (including self-loops) or if `out` is too small.
    pub fn topological_sort(&self, out: &mut [usize]) -> Option<usize> {
        let n = self.node_count;
        if out.len() < n {
            return None;
        }
        let mut indegree = [0u32; MAX_NODES];
        for i in 0..n {
            self.for_each_edge(i, |e| {
                indegree[e.to as usize] = indegree[e.to as usize].saturating_add(1);
            });
        }
        let mut ready = [0usize; MAX_NODES];
        let mut ready_len = 0usize;
        for (i, &deg) in indegree.iter().enumerate().take(n) {
            if deg == 0 {
                heap_push(&mut ready, &mut ready_len, i);
            }
        }
        let mut written = 0usize;
        while let Some(node) = heap_pop(&mut ready, &mut ready_len) {
            out[written] = node;
            written += 1;
            self.for_each_edge(node, |e| {
                let to = e.to as usize;
                indegree[to] = indegree[to].saturating_sub(1);
                if indegree[to] == 0 {
                    heap_push(&mut ready, &mut ready_len, to);
                }
            });
        }
        (written == n).then_some(written)
    }

    /// True if the graph contains a self-loop or multi-node cycle.
    pub fn has_cycle(&self) -> bool {
        let mut order = [0usize; MAX_NODES];
        self.topological_sort(&mut order).is_none()
    }
}

/// One scheduled deterministic signal/pulse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pulse {
    /// Node.
    pub node: u16,
    /// Deliver tick.
    pub deliver_tick: u64,
    /// Payload.
    pub payload: u32,
    /// Seq.
    pub seq: u32,
}

impl Ord for Pulse {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.deliver_tick
            .cmp(&other.deliver_tick)
            .then_with(|| self.node.cmp(&other.node))
            .then_with(|| self.seq.cmp(&other.seq))
    }
}

impl PartialOrd for Pulse {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Fixed-capacity deterministic pulse priority queue ordered by `(deliver_tick, node, seq)`.
pub struct PulseRouter<const MAX_PULSES: usize> {
    heap: [Pulse; MAX_PULSES],
    len: usize,
    next_seq: u32,
    dropped: u32,
}

impl<const MAX_PULSES: usize> Default for PulseRouter<MAX_PULSES> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const MAX_PULSES: usize> PulseRouter<MAX_PULSES> {
    const EMPTY: Pulse = Pulse {
        node: 0,
        deliver_tick: 0,
        payload: 0,
        seq: 0,
    };

    /// Create a new instance.
    pub const fn new() -> Self {
        Self {
            heap: [Self::EMPTY; MAX_PULSES],
            len: 0,
            next_seq: 0,
            dropped: 0,
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.len = 0;
        self.next_seq = 0;
        self.dropped = 0;
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Dropped pulses.
    pub fn dropped_pulses(&self) -> u32 {
        self.dropped
    }

    /// Schedule a pulse. Drops safely and increments `dropped_pulses()` when full.
    pub fn emit(&mut self, node: u16, deliver_tick: u64, payload: u32) -> bool {
        if self.len >= MAX_PULSES {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        let pulse = Pulse {
            node,
            deliver_tick,
            payload,
            seq: self.next_seq,
        };
        self.next_seq = self.next_seq.wrapping_add(1);
        heap_push(&mut self.heap, &mut self.len, pulse);
        true
    }

    /// Deliver all due pulses (`deliver_tick <= tick`) in deterministic order.
    /// When `on_deliver` returns `Some(next_payload)`, propagate along outgoing edges.
    /// Capped at `MAX_PULSES` deliveries per tick to guard against 0-delay cycles.
    pub fn advance_tick<const MN: usize, const ME: usize>(
        &mut self,
        tick: u64,
        graph: &FixedGraph<MN, ME>,
        mut on_deliver: impl FnMut(Pulse) -> Option<u32>,
    ) -> usize {
        let mut delivered = 0usize;
        while delivered < MAX_PULSES && self.len > 0 && self.heap[0].deliver_tick <= tick {
            let Some(pulse) = heap_pop(&mut self.heap, &mut self.len) else {
                break;
            };
            delivered += 1;
            if let Some(next_payload) = on_deliver(pulse)
                && (pulse.node as usize) < graph.node_count
            {
                let mut cur = graph.head[pulse.node as usize];
                while cur >= 0 {
                    let idx = cur as usize;
                    let due = tick.saturating_add(graph.edge_delay[idx] as u64);
                    self.emit(graph.edge_to[idx], due, next_payload);
                    cur = graph.edge_next[idx];
                }
            }
        }
        if delivered == MAX_PULSES {
            while self.len > 0 && self.heap[0].deliver_tick <= tick {
                let _ = heap_pop(&mut self.heap, &mut self.len);
                self.dropped = self.dropped.saturating_add(1);
            }
        }
        delivered
    }
}
