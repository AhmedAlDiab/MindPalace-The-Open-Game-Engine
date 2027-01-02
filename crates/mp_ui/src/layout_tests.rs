use mp_platform::SafeAreaInsets;

use crate::{Align, Justify, LayoutEngine, Position, UINode, UIRect, UIStyle, compute_layout};

fn centered_overlay() -> UINode {
    UINode::with_children(
        UIStyle::column()
            .with_position(Position::Absolute)
            .with_inset([0.0; 4])
            .with_align(Align::Center)
            .with_justify(Justify::Center),
        vec![UINode::leaf(40.0, 20.0)],
    )
}

#[test]
fn absolute_inset_fills_parent_without_moving_siblings() {
    let sibling = UINode::leaf(60.0, 20.0);
    let baseline = compute_layout(
        &UINode::with_children(UIStyle::column(), vec![sibling.clone()]),
        [200.0, 100.0],
        SafeAreaInsets::ZERO,
    );
    let tree = UINode::with_children(UIStyle::column(), vec![sibling, centered_overlay()]);
    let layout = compute_layout(&tree, [200.0, 100.0], SafeAreaInsets::ZERO);
    assert_eq!(
        layout.get(0),
        Some(UIRect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        })
    );
    assert_eq!(layout.get(1), baseline.get(1));
    assert_eq!(
        layout.get(2),
        Some(UIRect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        })
    );
    assert_eq!(
        layout.get(3),
        Some(UIRect {
            x: 80.0,
            y: 40.0,
            width: 40.0,
            height: 20.0,
        })
    );
}

#[test]
fn cached_layout_tracks_absolute_inset_and_position_changes() {
    let mut tree = UINode::with_children(
        UIStyle::column(),
        vec![UINode::leaf(60.0, 20.0), centered_overlay()],
    );
    let mut engine = LayoutEngine::new();
    let absolute = engine.compute(&tree, [200.0, 100.0], SafeAreaInsets::ZERO);
    assert_eq!(
        absolute.get(2),
        Some(UIRect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        })
    );

    tree.children[1].style.position = Position::Relative;
    let relative = engine.compute(&tree, [200.0, 100.0], SafeAreaInsets::ZERO);
    assert_ne!(relative.get(2), absolute.get(2));
    assert_eq!(
        relative.get(2),
        Some(UIRect {
            x: 0.0,
            y: 20.0,
            width: 200.0,
            height: 20.0,
        })
    );
    assert_eq!(
        relative.get(3),
        Some(UIRect {
            x: 80.0,
            y: 20.0,
            width: 40.0,
            height: 20.0,
        })
    );

    tree.children[1].style.position = Position::Absolute;
    let restored = engine.compute(&tree, [200.0, 100.0], SafeAreaInsets::ZERO);
    assert_eq!(
        restored.get(2),
        Some(UIRect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        })
    );

    tree.children[1].style.inset = [10.0, 20.0, 30.0, 40.0];
    let shifted = engine.compute(&tree, [200.0, 100.0], SafeAreaInsets::ZERO);
    assert_eq!(
        shifted.get(2),
        Some(UIRect {
            x: 10.0,
            y: 20.0,
            width: 160.0,
            height: 40.0,
        })
    );
    assert_eq!(
        shifted.get(3),
        Some(UIRect {
            x: 70.0,
            y: 30.0,
            width: 40.0,
            height: 20.0,
        })
    );
}

#[test]
fn root_modal_fills_viewport_and_centers_child() {
    let root = UINode::with_children(
        UIStyle::column()
            .with_position(Position::Absolute)
            .with_inset([0.0; 4])
            .with_align(Align::Center)
            .with_justify(Justify::Center),
        vec![UINode::leaf(100.0, 50.0)],
    );
    let layout = compute_layout(&root, [200.0, 100.0], SafeAreaInsets::ZERO);
    assert_eq!(
        layout.get(0),
        Some(UIRect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        })
    );
    assert_eq!(
        layout.get(1),
        Some(UIRect {
            x: 50.0,
            y: 25.0,
            width: 100.0,
            height: 50.0,
        })
    );
}

#[test]
fn nested_overlay_anchors_to_viewport_without_displacing_siblings() {
    let sibling_a = UINode::leaf(60.0, 20.0);
    let sibling_b = UINode::leaf(60.0, 20.0);
    let overlay = UINode::with_children(
        UIStyle::column()
            .with_position(Position::Absolute)
            .with_inset([0.0; 4])
            .with_align(Align::Center)
            .with_justify(Justify::Center),
        vec![UINode::leaf(80.0, 40.0)],
    )
    .with_overlay(true);
    let sub_stack = UINode::with_children(
        UIStyle::sized(200.0, 64.0),
        vec![sibling_a.clone(), overlay, sibling_b.clone()],
    );
    let root = UINode::with_children(
        UIStyle::column(),
        vec![UINode::leaf(200.0, 50.0), sub_stack],
    );
    let mut engine = LayoutEngine::new();
    let layout = engine.compute(&root, [400.0, 300.0], SafeAreaInsets::ZERO);
    // Sibling A and B stay in normal flow inside sub_stack (node 2) at y=50..90.
    assert_eq!(
        layout.get(3),
        Some(UIRect {
            x: 0.0,
            y: 50.0,
            width: 60.0,
            height: 20.0,
        })
    );
    assert_eq!(
        layout.get(6),
        Some(UIRect {
            x: 0.0,
            y: 70.0,
            width: 60.0,
            height: 20.0,
        })
    );
    // Overlay (node 4) fills full viewport (0, 0, 400, 300) and centers its child (node 5).
    assert_eq!(
        layout.get(4),
        Some(UIRect {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 300.0,
        })
    );
    assert_eq!(
        layout.get(5),
        Some(UIRect {
            x: 160.0,
            y: 130.0,
            width: 80.0,
            height: 40.0,
        })
    );
}
