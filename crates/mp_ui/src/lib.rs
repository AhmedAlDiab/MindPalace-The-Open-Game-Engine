//! GPU-free flexbox UI layout built on `taffy`.
//!
//! This crate is the single owner of the layout engine. It has no `wgpu`,
//! `winit` or renderer dependency, so `mp_runtime` can own a [`LayoutEngine`]
//! without pulling the GPU stack into its UI API, and `mp_render_2d` re-exports
//! the same types and function for render-side code.
//!
//! * [`UINode`] / [`UIStyle`] describe the tree in physical pixels.
//! * [`LayoutEngine`] keeps one `TaffyTree` alive and reuses it, so a warmed
//!   HUD layout allocates nothing per frame.
//! * [`compute_layout`] is the one-shot helper for tests and tools.
//!
//! Primary types: [`UINode`], [`UIStyle`], [`LayoutEngine`], [`PinAnchor`],
//! and [`compute_layout`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

pub mod anchor;
pub mod layout;
pub mod tree;

pub use anchor::{PinAnchor, anchored_rect, clamp_rect_inside};
pub use layout::{LayoutEngine, compute_layout};
pub use tree::{Align, FlexAxis, Justify, Position, UILayout, UINode, UIRect, UIStyle};

#[cfg(test)]
#[path = "layout_tests.rs"]
mod layout_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use mp_platform::SafeAreaInsets;

    #[test]
    fn engine_matches_one_shot_layout() {
        let root = UINode::with_children(
            UIStyle::row().with_gap(8.0),
            vec![UINode::leaf(40.0, 20.0), UINode::leaf(40.0, 20.0)],
        );
        let insets = SafeAreaInsets::new(10, 20, 10, 30);
        let expected = compute_layout(&root, [200.0, 100.0], insets);

        let mut engine = LayoutEngine::new();
        let actual = engine.compute(&root, [200.0, 100.0], insets);
        assert_eq!(actual, expected);

        // Same shape, different viewport: the engine reuses its tree.
        let resized = engine.compute(&root, [300.0, 100.0], insets);
        assert_eq!(resized.len(), 3);
        assert!((resized.rects[0].width - 300.0).abs() < 0.01);
    }

    #[test]
    fn shape_change_rebuilds_the_tree() {
        let mut engine = LayoutEngine::new();
        let one = UINode::with_children(UIStyle::column(), vec![UINode::leaf(10.0, 10.0)]);
        let two = UINode::with_children(
            UIStyle::column(),
            vec![UINode::leaf(10.0, 10.0), UINode::leaf(10.0, 10.0)],
        );
        assert_eq!(
            engine
                .compute(&one, [100.0, 100.0], SafeAreaInsets::ZERO)
                .len(),
            2
        );
        assert_eq!(
            engine
                .compute(&two, [100.0, 100.0], SafeAreaInsets::ZERO)
                .len(),
            3
        );
        assert_eq!(
            engine
                .compute(&one, [100.0, 100.0], SafeAreaInsets::ZERO)
                .len(),
            2
        );
    }

    #[test]
    fn empty_viewport_does_not_panic() {
        let root = UINode::leaf(0.0, 0.0);
        let layout = compute_layout(&root, [0.0, 0.0], SafeAreaInsets::ZERO);
        assert_eq!(layout.len(), 1);
    }
}
