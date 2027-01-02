//! The reusable layout engine.
//!
//! [`LayoutEngine`] keeps a `TaffyTree` alive across frames. A tree whose shape
//! did not change only gets its styles updated, so a warmed HUD layout performs
//! no heap allocation. A shape change rebuilds the tree (that path allocates).

use mp_platform::SafeAreaInsets;
use taffy::prelude::*;
use taffy::{Display, FlexDirection, NodeId, Style, TaffyTree};

use crate::tree::{
    Align, FlexAxis, Justify, Position as StylePosition, UILayout, UINode, UIRect, UIStyle,
};

/// One-shot layout for tests, tools and cold paths.
pub fn compute_layout(root: &UINode, viewport: [f32; 2], insets: SafeAreaInsets) -> UILayout {
    let mut engine = LayoutEngine::new();
    engine.compute(root, viewport, insets)
}

/// Inputs that decide the layout. `taffy` allocates a few small vectors per
/// flex container on every computation, so a frame with unchanged geometry
/// returns the cached rectangles instead of re-running the solver.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CacheKey {
    shape: u64,
    viewport: [f32; 2],
    insets: [u32; 4],
    styles: u64,
}

/// Reusable `taffy` tree.
pub struct LayoutEngine {
    tree: TaffyTree<()>,
    /// Node IDs in the order they were created (post-order: children first).
    nodes: Vec<NodeId>,
    /// Fingerprint of the tree shape the IDs belong to.
    shape: u64,
    /// Scratch rectangles, reused between frames.
    rects: Vec<UIRect>,
    /// Inputs of the last successful computation.
    cached: Option<CacheKey>,
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutEngine {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            tree: TaffyTree::new(),
            nodes: Vec::new(),
            shape: 0,
            rects: Vec::new(),
            cached: None,
        }
    }

    /// Pre-reserve room for `nodes` layout nodes.
    pub fn with_capacity(nodes: usize) -> Self {
        Self {
            tree: TaffyTree::with_capacity(nodes),
            nodes: Vec::with_capacity(nodes),
            shape: 0,
            rects: Vec::with_capacity(nodes),
            cached: None,
        }
    }

    /// Drop the cached result so the next call recomputes even when the
    /// inputs look unchanged, for example after mutating a rect by hand.
    pub fn invalidate(&mut self) {
        self.cached = None;
    }

    /// Lay out `root` and return a new [`UILayout`].
    pub fn compute(
        &mut self,
        root: &UINode,
        viewport: [f32; 2],
        insets: SafeAreaInsets,
    ) -> UILayout {
        let mut layout = UILayout::default();
        self.compute_into(root, viewport, insets, &mut layout);
        layout
    }

    /// Lay out `root` into a caller-owned [`UILayout`]. Reusing `out` keeps the
    /// hot path allocation-free.
    pub fn compute_into(
        &mut self,
        root: &UINode,
        viewport: [f32; 2],
        insets: SafeAreaInsets,
        out: &mut UILayout,
    ) {
        let shape = root.shape_hash();
        let key = CacheKey {
            shape,
            viewport,
            insets: [insets.left, insets.top, insets.right, insets.bottom],
            styles: style_hash(root),
        };
        if self.cached == Some(key) {
            out.rects.clear();
            out.rects.extend_from_slice(&self.rects);
            return;
        }

        if shape != self.shape || self.nodes.is_empty() {
            if !self.rebuild(root, viewport, insets) {
                out.rects.clear();
                return;
            }
            self.shape = shape;
        } else {
            let mut index = 0;
            self.update_styles(root, viewport, insets, true, &mut index);
        }

        let Some(&root_id) = self.nodes.last() else {
            out.rects.clear();
            return;
        };
        let available = Size {
            width: AvailableSpace::Definite(viewport[0].max(0.0)),
            height: AvailableSpace::Definite(viewport[1].max(0.0)),
        };
        if let Err(error) = self.tree.compute_layout(root_id, available) {
            log::error!("UI layout computation failed: {error}");
            out.rects.clear();
            return;
        }

        self.rects.clear();
        let ok = self.collect(root, root_id, 0.0, 0.0, true);
        self.finish_collect(ok, key, out);
    }

    fn finish_collect(&mut self, ok: bool, key: CacheKey, out: &mut UILayout) {
        if !ok {
            self.rects.clear();
            self.cached = None;
            out.rects.clear();
            return;
        }
        self.cached = Some(key);
        out.rects.clear();
        out.rects.extend_from_slice(&self.rects);
    }

    fn rebuild(&mut self, root: &UINode, viewport: [f32; 2], insets: SafeAreaInsets) -> bool {
        self.tree = TaffyTree::with_capacity(root.node_count());
        self.nodes.clear();
        self.nodes.reserve(root.node_count());
        let success = self.build(root, viewport, insets, true).is_some();
        self.finish_rebuild(success)
    }
    fn finish_rebuild(&mut self, success: bool) -> bool {
        if !success {
            self.nodes.clear();
            self.cached = None;
        }
        success
    }

    fn build(
        &mut self,
        node: &UINode,
        viewport: [f32; 2],
        insets: SafeAreaInsets,
        is_root: bool,
    ) -> Option<NodeId> {
        let mut children = Vec::with_capacity(node.children.len());
        for child in &node.children {
            children.push(self.build(child, viewport, insets, false)?);
        }
        let style = to_taffy_style(
            &node.style,
            node.hidden,
            node.overlay,
            viewport,
            insets,
            is_root,
        );
        let id = match self.tree.new_with_children(style, &children) {
            Ok(id) => id,
            Err(error) => {
                log::error!("UI layout tree build failed: {error}");
                return None;
            }
        };
        self.nodes.push(id);
        Some(id)
    }

    /// Post-order walk that matches the creation order in `nodes`.
    fn update_styles(
        &mut self,
        node: &UINode,
        viewport: [f32; 2],
        insets: SafeAreaInsets,
        is_root: bool,
        index: &mut usize,
    ) {
        for child in &node.children {
            self.update_styles(child, viewport, insets, false, index);
        }
        let Some(&id) = self.nodes.get(*index) else {
            return;
        };
        *index += 1;
        let style = to_taffy_style(
            &node.style,
            node.hidden,
            node.overlay,
            viewport,
            insets,
            is_root,
        );
        if let Err(error) = self.tree.set_style(id, style) {
            log::error!("UI layout style update failed: {error}");
        }
    }

    fn collect(
        &mut self,
        ui_node: &UINode,
        node: NodeId,
        parent_x: f32,
        parent_y: f32,
        is_root: bool,
    ) -> bool {
        let Ok(layout) = self.tree.layout(node) else {
            return false;
        };
        let (x, y) = if !is_root && ui_node.overlay && !ui_node.hidden {
            (
                ui_node.style.inset[0].max(0.0),
                ui_node.style.inset[1].max(0.0),
            )
        } else {
            (parent_x + layout.location.x, parent_y + layout.location.y)
        };
        self.rects.push(UIRect {
            x,
            y,
            width: layout.size.width,
            height: layout.size.height,
        });
        let Ok(children) = self.tree.children(node) else {
            return false;
        };
        if ui_node.children.len() != children.len() {
            return false;
        }
        for (child_node, child_id) in ui_node.children.iter().zip(children) {
            if !self.collect(child_node, child_id, x, y, false) {
                return false;
            }
        }
        true
    }
}

fn to_taffy_style(
    style: &UIStyle,
    hidden: bool,
    overlay: bool,
    viewport: [f32; 2],
    insets: SafeAreaInsets,
    is_root: bool,
) -> Style {
    let (width, height) = if is_root || overlay {
        (
            style.width.unwrap_or(viewport[0].max(0.0)),
            style.height.unwrap_or(viewport[1].max(0.0)),
        )
    } else {
        (
            style.width.unwrap_or(f32::NAN),
            style.height.unwrap_or(f32::NAN),
        )
    };

    // Safe-area insets only affect the root; child padding is authored.
    let extra = if is_root {
        [
            insets.left as f32,
            insets.top as f32,
            insets.right as f32,
            insets.bottom as f32,
        ]
    } else {
        [0.0; 4]
    };

    Style {
        display: if hidden { Display::None } else { Display::Flex },
        position: if !is_root && (style.position == StylePosition::Absolute || overlay) {
            taffy::Position::Absolute
        } else {
            taffy::Position::Relative
        },
        size: Size {
            width: dimension(width),
            height: dimension(height),
        },
        inset: Rect {
            left: length_auto(style.inset[0]),
            right: length_auto(style.inset[2]),
            top: length_auto(style.inset[1]),
            bottom: length_auto(style.inset[3]),
        },
        padding: Rect {
            left: length(style.padding[0] + extra[0]),
            right: length(style.padding[2] + extra[2]),
            top: length(style.padding[1] + extra[1]),
            bottom: length(style.padding[3] + extra[3]),
        },
        margin: Rect {
            left: length_auto(style.margin[0]),
            right: length_auto(style.margin[2]),
            top: length_auto(style.margin[1]),
            bottom: length_auto(style.margin[3]),
        },
        gap: Size {
            width: length(style.gap),
            height: length(style.gap),
        },
        flex_direction: match style.flex_direction {
            FlexAxis::Row => FlexDirection::Row,
            FlexAxis::Column => FlexDirection::Column,
        },
        align_items: match style.align_items {
            Align::Start => AlignItems::START,
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::END,
            Align::Stretch => AlignItems::STRETCH,
        },
        justify_content: match style.justify_content {
            Justify::Start => JustifyContent::START,
            Justify::Center => JustifyContent::CENTER,
            Justify::End => JustifyContent::END,
            Justify::SpaceBetween => JustifyContent::SPACE_BETWEEN,
        },
        flex_grow: style.flex_grow.max(0.0),
        ..Default::default()
    }
}

/// Hash of every style value that can change the result. Geometry-only text
/// updates keep the hash stable, so the cached layout stays valid.
fn style_hash(root: &UINode) -> u64 {
    fn mix(hash: &mut u64, value: u64) {
        *hash ^= value.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        *hash = hash.rotate_left(27).wrapping_mul(0x85EB_CA6B);
    }
    fn float(hash: &mut u64, value: f32) {
        mix(hash, value.to_bits() as u64);
    }
    fn walk(node: &UINode, hash: &mut u64) {
        let style = &node.style;
        mix(hash, u64::from(node.hidden));
        mix(hash, u64::from(node.overlay));
        mix(hash, u64::from(style.width.is_some()));
        if let Some(w) = style.width {
            float(hash, w);
        }
        mix(hash, u64::from(style.height.is_some()));
        if let Some(h) = style.height {
            float(hash, h);
        }
        for value in style
            .padding
            .iter()
            .chain(style.margin.iter())
            .chain(style.inset.iter())
        {
            float(hash, *value);
        }
        mix(hash, style.position as u64);
        float(hash, style.gap);
        float(hash, style.flex_grow);
        mix(hash, style.flex_direction as u64);
        mix(hash, style.align_items as u64);
        mix(hash, style.justify_content as u64);
        for child in &node.children {
            walk(child, hash);
        }
    }
    let mut hash = 0x9E37_79B9_7F4A_7C15u64;
    walk(root, &mut hash);
    hash
}

fn dimension(value: f32) -> Dimension {
    if value.is_finite() {
        Dimension::length(value.max(0.0))
    } else {
        Dimension::auto()
    }
}

fn length(value: f32) -> LengthPercentage {
    LengthPercentage::length(value.max(0.0))
}

fn length_auto(value: f32) -> LengthPercentageAuto {
    LengthPercentageAuto::length(value.max(0.0))
}

#[test]
fn reparented_identical_styles_invalidate_cached_layout() {
    let mut engine = LayoutEngine::new();
    let mut root = UINode {
        children: vec![UINode::leaf(10., 10.), UINode::leaf(10., 10.)],
        ..Default::default()
    };
    let before = engine.compute(&root, [100.; 2], Default::default());
    let child = root.children.pop().unwrap();
    root.children[0].children.push(child);
    let after = engine.compute(&root, [100.; 2], Default::default());
    assert_ne!(before, after);
}
#[test]
fn failed_layout_rebuild_clears_partial_nodes_and_cache() {
    let mut e = LayoutEngine::new();
    e.compute(&UINode::default(), [20.; 2], Default::default());
    let old = e.shape;
    assert!(!e.finish_rebuild(false));
    assert!(e.nodes.is_empty() && e.cached.is_none());
    assert_eq!(old, e.shape);
}
#[test]
fn style_hash_distinguishes_none_from_some_negative_one() {
    let none = UINode::default();
    let some_neg = UINode {
        style: UIStyle {
            width: Some(-1.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let some_neg_h = UINode {
        style: UIStyle {
            height: Some(-1.0),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_ne!(style_hash(&none), style_hash(&some_neg));
    assert_ne!(style_hash(&none), style_hash(&some_neg_h));
    assert_ne!(style_hash(&some_neg), style_hash(&some_neg_h));
}
#[test]
fn collect_bailout_skips_caching_and_clears_output() {
    let mut e = LayoutEngine::new();
    let root = UINode::default();
    let mut out = UILayout::default();
    e.compute_into(&root, [20.; 2], Default::default(), &mut out);
    let key = e.cached.expect("cached after valid layout");
    assert!(!out.rects.is_empty());
    e.finish_collect(false, key, &mut out);
    assert!(e.cached.is_none());
    assert!(e.rects.is_empty());
    assert!(out.rects.is_empty());
}
#[test]
fn hidden_node_reflows_siblings_and_restores() {
    let mut engine = LayoutEngine::new();
    let mut root = UINode {
        children: vec![UINode::leaf(10., 10.), UINode::leaf(10., 10.)],
        ..Default::default()
    };
    let before = engine.compute(&root, [100.; 2], Default::default());
    assert_eq!(before.get(1).unwrap().y, 0.0);
    assert_eq!(before.get(2).unwrap().y, 10.0);
    root.children[0].hidden = true;
    let hidden = engine.compute(&root, [100.; 2], Default::default());
    assert_eq!(hidden.get(2).unwrap().y, 0.0);
    assert!(hidden.get(2).unwrap().y < before.get(2).unwrap().y);
    root.children[0].hidden = false;
    let restored = engine.compute(&root, [100.; 2], Default::default());
    assert_eq!(restored, before);
}
#[test]
fn style_hash_distinguishes_hidden_toggle() {
    let visible = UINode::default();
    let mut hidden = visible.clone();
    hidden.hidden = true;
    assert_ne!(style_hash(&visible), style_hash(&hidden));
}
