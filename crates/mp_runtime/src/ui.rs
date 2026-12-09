//! HUD UI tree owned by the runtime.
//!
//! [`UiTree`] pairs a [`mp_ui::UINode`] tree with one reusable
//! [`mp_ui::LayoutEngine`] and its last [`mp_ui::UILayout`]. Rebuilding the
//! root and calling [`UiTree::update`] each frame performs no heap allocation
//! once the tree is warm (proven by `tests/zero_allocation_ui.rs`).

use mp_platform::SafeAreaInsets;
use mp_ui::{LayoutEngine, UILayout, UINode, UIRect};

/// Root node plus cached layout.
pub struct UiTree {
    engine: LayoutEngine,
    root: UINode,
    layout: UILayout,
}

impl UiTree {
    /// Build a tree around `root`.
    pub fn new(root: UINode) -> Self {
        let nodes = root.node_count();
        Self {
            engine: LayoutEngine::with_capacity(nodes),
            root,
            layout: UILayout::default(),
        }
    }

    /// Create an empty tree; call [`UiTree::set_root`] before layout.
    pub fn empty() -> Self {
        Self {
            engine: LayoutEngine::new(),
            root: UINode::default(),
            layout: UILayout::default(),
        }
    }

    /// Replace the tree. The next [`UiTree::update`] rebuilds the cached nodes.
    pub fn set_root(&mut self, root: UINode) {
        self.root = root;
    }

    pub fn root(&self) -> &UINode {
        &self.root
    }

    pub fn root_mut(&mut self) -> &mut UINode {
        &mut self.root
    }

    pub fn layout(&self) -> &UILayout {
        &self.layout
    }

    pub fn layout_mut(&mut self) -> &mut UILayout {
        &mut self.layout
    }

    /// Rectangle of node `index` in pre-order.
    pub fn rect(&self, index: usize) -> Option<UIRect> {
        self.layout.get(index)
    }

    /// Lay the tree out at `viewport` size, inset by `insets`.
    pub fn update(&mut self, viewport: [f32; 2], insets: SafeAreaInsets) {
        self.engine
            .compute_into(&self.root, viewport, insets, &mut self.layout);
    }
}

impl Default for UiTree {
    fn default() -> Self {
        Self::empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_ui::{UINode, UIStyle};

    #[test]
    fn update_fills_the_cached_layout() {
        let mut tree = UiTree::new(UINode::with_children(
            UIStyle::row().with_padding([10.0, 20.0, 10.0, 20.0]),
            vec![UINode::leaf(30.0, 30.0)],
        ));
        tree.update([200.0, 100.0], SafeAreaInsets::ZERO);
        assert_eq!(tree.layout().len(), 2);
        assert_eq!(tree.rect(1).map(|rect| rect.x), Some(10.0));
    }

    #[test]
    fn set_root_changes_the_result() {
        let mut tree = UiTree::empty();
        tree.set_root(UINode::leaf(20.0, 20.0));
        tree.update([50.0, 50.0], SafeAreaInsets::ZERO);
        assert_eq!(tree.layout().len(), 1);
        tree.set_root(UINode::with_children(
            UIStyle::column(),
            vec![UINode::leaf(10.0, 10.0)],
        ));
        tree.update([50.0, 50.0], SafeAreaInsets::ZERO);
        assert_eq!(tree.layout().len(), 2);
    }
}
