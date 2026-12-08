//! `taffy` flexbox layout for 2D UI, with safe-area-aware root padding.
//!
//! The UI tree is layout-only: it produces absolute rectangles in physical
//! pixels which the game turns into sprites or 9-slice quads. The root node's
//! padding is automatically grown by [`SafeAreaInsets`] so content never sits
//! under a notch, status bar or gesture area.
//!
//! Taffy's `Layout::location` is relative to the parent, so this module walks
//! the computed tree and accumulates absolute positions in pre-order.

use mp_platform::SafeAreaInsets;
use taffy::prelude::*;
use taffy::{FlexDirection, Style, TaffyTree};

/// Main-axis direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlexAxis {
    #[default]
    Column,
    Row,
}

/// Cross-axis alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

/// Main-axis distribution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
}

/// One node's layout style, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIStyle {
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// `[left, top, right, bottom]`.
    pub padding: [f32; 4],
    /// `[left, top, right, bottom]`.
    pub margin: [f32; 4],
    pub gap: f32,
    pub flex_direction: FlexAxis,
    pub align_items: Align,
    pub justify_content: Justify,
    pub flex_grow: f32,
}

impl Default for UIStyle {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            padding: [0.0; 4],
            margin: [0.0; 4],
            gap: 0.0,
            flex_direction: FlexAxis::Column,
            align_items: Align::Stretch,
            justify_content: Justify::Start,
            flex_grow: 0.0,
        }
    }
}

impl UIStyle {
    pub fn row() -> Self {
        Self {
            flex_direction: FlexAxis::Row,
            ..Self::default()
        }
    }

    pub fn column() -> Self {
        Self::default()
    }

    pub fn sized(width: f32, height: f32) -> Self {
        Self {
            width: Some(width),
            height: Some(height),
            ..Self::default()
        }
    }

    pub fn with_padding(mut self, padding: [f32; 4]) -> Self {
        self.padding = padding;
        self
    }

    pub fn with_gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    pub fn with_align(mut self, align: Align) -> Self {
        self.align_items = align;
        self
    }

    pub fn with_justify(mut self, justify: Justify) -> Self {
        self.justify_content = justify;
        self
    }

    pub fn with_grow(mut self, flex_grow: f32) -> Self {
        self.flex_grow = flex_grow;
        self
    }
}

/// A layout node. Leaves usually carry an explicit size; containers carry
/// children and a flex direction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UINode {
    pub style: UIStyle,
    pub children: Vec<UINode>,
}

impl UINode {
    pub fn new(style: UIStyle) -> Self {
        Self {
            style,
            children: Vec::new(),
        }
    }

    pub fn leaf(width: f32, height: f32) -> Self {
        Self::new(UIStyle::sized(width, height))
    }

    pub fn with_children(style: UIStyle, children: Vec<UINode>) -> Self {
        Self { style, children }
    }

    pub fn push(&mut self, child: UINode) -> &mut Self {
        self.children.push(child);
        self
    }
}

/// An absolute rectangle in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UIRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl UIRect {
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.width * 0.5, self.y + self.height * 0.5]
    }
}

/// Computed rectangles in pre-order (root first, then depth-first children).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UILayout {
    pub rects: Vec<UIRect>,
}

impl UILayout {
    pub fn root(&self) -> Option<UIRect> {
        self.rects.first().copied()
    }

    pub fn len(&self) -> usize {
        self.rects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }
}

/// Lay out `root` inside `viewport` (physical pixels).
///
/// Safe-area insets are added to the root node's padding. The root is forced to
/// the viewport size unless the caller gave it an explicit size.
pub fn compute_layout(root: &UINode, viewport: [f32; 2], insets: SafeAreaInsets) -> UILayout {
    let mut tree: TaffyTree<()> = TaffyTree::new();
    let root_id = match build(&mut tree, root, viewport, insets, true) {
        Ok(id) => id,
        Err(error) => {
            log::error!("UI layout tree build failed: {error}");
            return UILayout::default();
        }
    };

    let available = Size {
        width: AvailableSpace::Definite(viewport[0].max(0.0)),
        height: AvailableSpace::Definite(viewport[1].max(0.0)),
    };
    if let Err(error) = tree.compute_layout(root_id, available) {
        log::error!("UI layout computation failed: {error}");
        return UILayout::default();
    }

    let mut layout = UILayout::default();
    collect(&tree, root_id, 0.0, 0.0, &mut layout.rects);
    layout
}

fn build(
    tree: &mut TaffyTree<()>,
    node: &UINode,
    viewport: [f32; 2],
    insets: SafeAreaInsets,
    is_root: bool,
) -> Result<NodeId, taffy::TaffyError> {
    let mut children = Vec::with_capacity(node.children.len());
    for child in &node.children {
        children.push(build(tree, child, viewport, insets, false)?);
    }
    let style = to_taffy_style(&node.style, viewport, insets, is_root);
    tree.new_with_children(style, &children)
}

fn to_taffy_style(
    style: &UIStyle,
    viewport: [f32; 2],
    insets: SafeAreaInsets,
    is_root: bool,
) -> Style {
    let (width, height) = if is_root {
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
        size: Size {
            width: dimension(width),
            height: dimension(height),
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
    if value == 0.0 {
        LengthPercentageAuto::length(0.0)
    } else {
        LengthPercentageAuto::length(value)
    }
}

fn collect(
    tree: &TaffyTree<()>,
    node: NodeId,
    parent_x: f32,
    parent_y: f32,
    out: &mut Vec<UIRect>,
) {
    let Ok(layout) = tree.layout(node) else {
        return;
    };
    let x = parent_x + layout.location.x;
    let y = parent_y + layout.location.y;
    out.push(UIRect {
        x,
        y,
        width: layout.size.width,
        height: layout.size.height,
    });

    let Ok(children) = tree.children(node) else {
        return;
    };
    for child in children {
        collect(tree, child, x, y, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // The first child starts after left/top padding.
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
    fn empty_viewport_does_not_panic() {
        let root = UINode::leaf(0.0, 0.0);
        let layout = compute_layout(&root, [0.0, 0.0], SafeAreaInsets::ZERO);
        assert_eq!(layout.len(), 1);
    }
}
