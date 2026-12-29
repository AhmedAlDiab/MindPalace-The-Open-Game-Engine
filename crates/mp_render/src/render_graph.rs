//! Zero-allocation frame render graph with offscreen `RenderTarget` / `ViewportNode`
//! composition and deterministic Kahn topological ordering.

use std::fmt;

use mp_core::Color;

use crate::command_list::CommandList;
use crate::handles::{NodeId, RenderTargetId, RenderTargetRef};
use crate::types::{DepthStencilAttachmentDesc, LoadOp, Scissor, Viewport};

/// Descriptor for one render-graph viewport node (offscreen target or surface).
#[derive(Clone, Copy, Debug)]
pub struct ViewportNodeDesc<'a> {
    /// Label.
    pub label: &'static str,
    /// Target.
    pub target: RenderTargetRef,
    /// Viewport.
    pub viewport: Option<Viewport>,
    /// Scissor.
    pub scissor: Option<Scissor>,
    /// Clear color.
    pub clear_color: Option<Color>,
    /// Resolve target.
    pub resolve_target: Option<RenderTargetRef>,
    /// Depth stencil.
    pub depth_stencil: Option<DepthStencilAttachmentDesc>,
    /// Offscreen targets sampled by this node (creates implicit read-after-write edges).
    pub reads: &'a [RenderTargetId],
}

impl<'a> ViewportNodeDesc<'a> {
    /// Create a new instance.
    pub const fn new(label: &'static str, target: RenderTargetRef) -> Self {
        Self {
            label,
            target,
            viewport: None,
            scissor: None,
            clear_color: None,
            resolve_target: None,
            depth_stencil: None,
            reads: &[],
        }
    }
}

/// Validation failure returned by [`RenderGraph::depends_on`] or [`RenderGraph::compile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderGraphError {
    /// Self dependency variant.
    SelfDependency(NodeId),
    /// Cycle detected variant.
    CycleDetected,
    /// Invalid dependency variant.
    InvalidDependency(NodeId),
    /// Command or upload staging buffer exceeded `u32` indexing limits.
    CommandOverflow,
}

impl fmt::Display for RenderGraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SelfDependency(id) => write!(f, "render graph node {} depends on itself", id.0),
            Self::CycleDetected => f.write_str("render graph contains a dependency cycle"),
            Self::InvalidDependency(id) => {
                write!(f, "render graph references invalid node {}", id.0)
            }
            Self::CommandOverflow => {
                f.write_str("command or upload staging buffer exceeded u32 limit")
            }
        }
    }
}

impl std::error::Error for RenderGraphError {}

struct GraphNode {
    label: &'static str,
    target: RenderTargetRef,
    viewport: Option<Viewport>,
    scissor: Option<Scissor>,
    clear_color: Option<Color>,
    resolve_target: Option<RenderTargetRef>,
    depth_stencil: Option<DepthStencilAttachmentDesc>,
    reads_start: usize,
    reads_len: usize,
}

/// Reusable frame-built DAG compiling viewport nodes into one [`CommandList`].
///
/// Calling [`RenderGraph::reset`] clears active node metadata and resets pooled
/// per-node command lists while retaining all heap capacities.
#[derive(Default)]
pub struct RenderGraph {
    nodes: Vec<GraphNode>,
    reads_pool: Vec<RenderTargetId>,
    node_cmds: Vec<CommandList>,
    node_count: usize,
    explicit_edges: Vec<(usize, usize)>,
    edges: Vec<(usize, usize)>,
    in_degree: Vec<u32>,
    ready: Vec<usize>,
    order: Vec<usize>,
    execution_ids: Vec<NodeId>,
    compiled: CommandList,
}

impl RenderGraph {
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return a copy configured with capacity.
    pub fn with_capacity(nodes: usize) -> Self {
        let mut node_cmds = Vec::with_capacity(nodes);
        for _ in 0..nodes {
            node_cmds.push(CommandList::new());
        }
        Self {
            nodes: Vec::with_capacity(nodes),
            reads_pool: Vec::with_capacity(nodes * 2),
            node_cmds,
            node_count: 0,
            explicit_edges: Vec::with_capacity(nodes * 2),
            edges: Vec::with_capacity(nodes * 4),
            in_degree: Vec::with_capacity(nodes),
            ready: Vec::with_capacity(nodes),
            order: Vec::with_capacity(nodes),
            execution_ids: Vec::with_capacity(nodes),
            compiled: CommandList::new(),
        }
    }

    /// Clear all nodes, edges, and compiled commands without freeing capacity.
    pub fn reset(&mut self) {
        self.nodes.clear();
        self.reads_pool.clear();
        for cmd in &mut self.node_cmds[..self.node_count] {
            cmd.reset();
        }
        self.node_count = 0;
        self.explicit_edges.clear();
        self.edges.clear();
        self.in_degree.clear();
        self.ready.clear();
        self.order.clear();
        self.execution_ids.clear();
        self.compiled.reset();
    }

    /// Add a viewport node and record its commands into a pooled [`CommandList`].
    pub fn add_node(
        &mut self,
        desc: ViewportNodeDesc<'_>,
        record: impl FnOnce(&mut CommandList),
    ) -> NodeId {
        let idx = self.node_count;
        if idx == self.node_cmds.len() {
            self.node_cmds.push(CommandList::new());
        } else {
            self.node_cmds[idx].reset();
        }
        record(&mut self.node_cmds[idx]);
        let reads_start = self.reads_pool.len();
        self.reads_pool.extend_from_slice(desc.reads);
        self.nodes.push(GraphNode {
            label: desc.label,
            target: desc.target,
            viewport: desc.viewport,
            scissor: desc.scissor,
            clear_color: desc.clear_color,
            resolve_target: desc.resolve_target,
            depth_stencil: desc.depth_stencil,
            reads_start,
            reads_len: desc.reads.len(),
        });
        self.node_count += 1;
        NodeId(u16::try_from(idx).expect("render graph node count exceeds u16::MAX"))
    }

    /// Declare that `dependent` must execute after `dependency`.
    pub fn depends_on(
        &mut self,
        dependent: NodeId,
        dependency: NodeId,
    ) -> Result<(), RenderGraphError> {
        let dep = dependency.0 as usize;
        let dst = dependent.0 as usize;
        if dep >= self.node_count {
            return Err(RenderGraphError::InvalidDependency(dependency));
        }
        if dst >= self.node_count {
            return Err(RenderGraphError::InvalidDependency(dependent));
        }
        if dep == dst {
            return Err(RenderGraphError::SelfDependency(dependent));
        }
        self.explicit_edges.push((dep, dst));
        Ok(())
    }

    /// Validate dependencies, sort deterministically (Kahn), and compile into one [`CommandList`].
    pub fn compile(&mut self) -> Result<&CommandList, RenderGraphError> {
        let n = self.node_count;
        self.edges.clear();
        self.in_degree.clear();
        self.in_degree.resize(n, 0);
        self.ready.clear();
        self.order.clear();
        self.execution_ids.clear();
        self.compiled.reset();

        for &(from, to) in &self.explicit_edges {
            if from >= n {
                return Err(RenderGraphError::InvalidDependency(NodeId(from as u16)));
            }
            if to >= n {
                return Err(RenderGraphError::InvalidDependency(NodeId(to as u16)));
            }
            if from == to {
                return Err(RenderGraphError::SelfDependency(NodeId(from as u16)));
            }
            push_unique_edge(&mut self.edges, &mut self.in_degree, from, to);
        }

        // Implicit read-after-write edges: any writer (node target, resolve target, or recorded pass) -> reader.
        for reader in 0..n {
            let start = self.nodes[reader].reads_start;
            let end = start + self.nodes[reader].reads_len;
            for r_idx in start..end {
                let read_rt = self.reads_pool[r_idx];
                for writer in 0..n {
                    if self.node_writes_offscreen(writer, read_rt) {
                        if writer == reader {
                            return Err(RenderGraphError::SelfDependency(NodeId(reader as u16)));
                        }
                        push_unique_edge(&mut self.edges, &mut self.in_degree, writer, reader);
                    }
                }
            }
        }

        for (i, &deg) in self.in_degree.iter().enumerate() {
            if deg == 0 {
                self.ready.push(i);
            }
        }

        while !self.ready.is_empty() {
            // Deterministic tie-break: always pop the smallest NodeId.
            let mut best_pos = 0;
            for pos in 1..self.ready.len() {
                if self.ready[pos] < self.ready[best_pos] {
                    best_pos = pos;
                }
            }
            let u = self.ready.swap_remove(best_pos);
            self.order.push(u);
            self.execution_ids.push(NodeId(u as u16));
            for &(from, to) in &self.edges {
                if from == u {
                    self.in_degree[to] -= 1;
                    if self.in_degree[to] == 0 {
                        self.ready.push(to);
                    }
                }
            }
        }

        if self.order.len() != n {
            return Err(RenderGraphError::CycleDetected);
        }

        for i in 0..self.order.len() {
            let idx = self.order[i];
            let node = &self.nodes[idx];
            let src = &self.node_cmds[idx];
            let already_clears = src.passes().iter().any(|p| {
                p.desc
                    .color
                    .is_some_and(|c| c.target == node.target && matches!(c.load, LoadOp::Clear(_)))
            });
            if let Some(color) = node.clear_color
                && !already_clears
            {
                self.compiled.clear_target(node.label, node.target, color);
            }
            self.compiled.append_with_overrides(
                src,
                node.target,
                node.viewport,
                node.scissor,
                node.resolve_target,
                node.depth_stencil,
            )?;
        }

        Ok(&self.compiled)
    }

    /// Compiled.
    pub fn compiled(&self) -> &CommandList {
        &self.compiled
    }

    /// Execution order.
    pub fn execution_order(&self) -> &[NodeId] {
        &self.execution_ids
    }

    fn node_writes_offscreen(&self, idx: usize, rt: RenderTargetId) -> bool {
        let needle = RenderTargetRef::Offscreen(rt);
        self.nodes[idx].target == needle
            || self.nodes[idx].resolve_target == Some(needle)
            || self.node_cmds[idx].writes_offscreen_target(rt)
    }
}

fn push_unique_edge(
    edges: &mut Vec<(usize, usize)>,
    in_degree: &mut [u32],
    from: usize,
    to: usize,
) {
    if !edges.contains(&(from, to)) {
        edges.push((from, to));
        in_degree[to] += 1;
    }
}
