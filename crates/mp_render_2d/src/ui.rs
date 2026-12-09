//! `taffy` flexbox layout, re-exported from [`mp_ui`].
//!
//! The layout engine lives in the GPU-free `mp_ui` crate so `mp_runtime` can
//! own it without depending on `wgpu` UI types. This module keeps the
//! `mp_render_2d::{UINode, compute_layout, ..}` paths that renderers and
//! examples already use.

pub use mp_ui::{
    Align, FlexAxis, Justify, LayoutEngine, UILayout, UINode, UIRect, UIStyle, compute_layout,
};

#[cfg(test)]
mod tests {
    use super::*;
    use mp_platform::SafeAreaInsets;

    #[test]
    fn root_is_inset_by_safe_area() {
        let root = UINode::with_children(
            UIStyle::column().with_gap(10.0),
            vec![UINode::leaf(100.0, 50.0)],
        );
        let insets = SafeAreaInsets::new(30, 60, 30, 90);
        let layout = compute_layout(&root, [400.0, 800.0], insets);
        assert_eq!(layout.len(), 2);
        let root_rect = layout.rects[0];
        assert!((root_rect.width - 400.0).abs() < 0.01);
        assert!((root_rect.height - 800.0).abs() < 0.01);
        let child = layout.rects[1];
        assert!((child.x - 30.0).abs() < 0.01);
        assert!((child.y - 60.0).abs() < 0.01);
    }

    #[test]
    fn row_layout_places_children_side_by_side() {
        let root = UINode::with_children(
            UIStyle::row().with_gap(10.0),
            vec![UINode::leaf(100.0, 50.0), UINode::leaf(100.0, 50.0)],
        );
        let layout = compute_layout(&root, [400.0, 200.0], SafeAreaInsets::ZERO);
        assert_eq!(layout.len(), 3);
        assert!((layout.rects[1].x - 0.0).abs() < 0.01);
        assert!((layout.rects[2].x - 110.0).abs() < 0.01);
    }

    #[test]
    fn reusable_engine_matches_one_shot() {
        let root = UINode::with_children(UIStyle::row(), vec![UINode::leaf(20.0, 20.0)]);
        let expected = compute_layout(&root, [100.0, 100.0], SafeAreaInsets::ZERO);
        let mut engine = LayoutEngine::new();
        let mut actual = UILayout::default();
        engine.compute_into(&root, [100.0, 100.0], SafeAreaInsets::ZERO, &mut actual);
        assert_eq!(actual, expected);
    }
}
