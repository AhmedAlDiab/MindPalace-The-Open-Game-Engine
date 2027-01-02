//! UI tree data model: styles, nodes and computed rectangles.

/// Main-axis direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlexAxis {
    #[default]
    /// Column variant.
    Column,
    /// Row variant.
    Row,
}

/// Cross-axis alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    /// Start variant.
    Start,
    /// Center variant.
    Center,
    /// End variant.
    End,
    /// Stretch variant.
    Stretch,
}

/// Main-axis distribution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    #[default]
    /// Start variant.
    Start,
    /// Center variant.
    Center,
    /// End variant.
    End,
    /// Space between variant.
    SpaceBetween,
}

/// How a node participates in its parent's flow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Position {
    /// Normal flex flow.
    #[default]
    Relative,
    /// Out of flow, anchored by [`UIStyle::inset`].
    Absolute,
}

/// One node's layout style, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIStyle {
    /// Width.
    pub width: Option<f32>,
    /// Height.
    pub height: Option<f32>,
    /// `[left, top, right, bottom]`.
    pub padding: [f32; 4],
    /// `[left, top, right, bottom]`.
    pub margin: [f32; 4],
    /// `[left, top, right, bottom]` inset for absolute positioning.
    pub inset: [f32; 4],
    /// Positioning mode.
    pub position: Position,
    /// Gap.
    pub gap: f32,
    /// Flex direction.
    pub flex_direction: FlexAxis,
    /// Align items.
    pub align_items: Align,
    /// Justify content.
    pub justify_content: Justify,
    /// Flex grow.
    pub flex_grow: f32,
}

impl Default for UIStyle {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            padding: [0.0; 4],
            margin: [0.0; 4],
            inset: [0.0; 4],
            position: Position::Relative,
            gap: 0.0,
            flex_direction: FlexAxis::Column,
            align_items: Align::Stretch,
            justify_content: Justify::Start,
            flex_grow: 0.0,
        }
    }
}

impl UIStyle {
    /// Row.
    pub fn row() -> Self {
        Self {
            flex_direction: FlexAxis::Row,
            ..Self::default()
        }
    }

    /// Column.
    pub fn column() -> Self {
        Self::default()
    }

    /// Sized.
    pub fn sized(width: f32, height: f32) -> Self {
        Self {
            width: Some(width),
            height: Some(height),
            ..Self::default()
        }
    }

    /// Return a copy configured with padding.
    pub fn with_padding(mut self, padding: [f32; 4]) -> Self {
        self.padding = padding;
        self
    }

    /// Return a copy configured with margin.
    pub fn with_margin(mut self, margin: [f32; 4]) -> Self {
        self.margin = margin;
        self
    }

    /// Return a copy configured with positioning mode.
    pub fn with_position(mut self, position: Position) -> Self {
        self.position = position;
        self
    }

    /// Return a copy configured with absolute inset.
    pub fn with_inset(mut self, inset: [f32; 4]) -> Self {
        self.inset = inset;
        self
    }

    /// Return a copy configured with gap.
    pub fn with_gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Return a copy configured with align.
    pub fn with_align(mut self, align: Align) -> Self {
        self.align_items = align;
        self
    }

    /// Return a copy configured with justify.
    pub fn with_justify(mut self, justify: Justify) -> Self {
        self.justify_content = justify;
        self
    }

    /// Return a copy configured with grow.
    pub fn with_grow(mut self, flex_grow: f32) -> Self {
        self.flex_grow = flex_grow;
        self
    }
}

/// A layout node. Leaves usually carry an explicit size; containers carry
/// children and a flex direction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UINode {
    /// Style.
    pub style: UIStyle,
    /// Children.
    pub children: Vec<UINode>,
    /// When true, the node and its whole subtree are hidden from layout
    /// (`Display::None`), rendering and hit-testing.
    pub hidden: bool,
    /// When true, lay out as a viewport-anchored overlay (size defaults to the
    /// viewport and origin anchors to viewport inset without displacing siblings).
    pub overlay: bool,
}

impl UINode {
    /// Create a new instance.
    pub fn new(style: UIStyle) -> Self {
        Self {
            style,
            children: Vec::new(),
            hidden: false,
            overlay: false,
        }
    }

    /// Leaf.
    pub fn leaf(width: f32, height: f32) -> Self {
        Self::new(UIStyle::sized(width, height))
    }

    /// Return a copy configured with children.
    pub fn with_children(style: UIStyle, children: Vec<UINode>) -> Self {
        Self {
            style,
            children,
            hidden: false,
            overlay: false,
        }
    }

    /// Return a copy configured as a viewport-anchored overlay.
    pub fn with_overlay(mut self, overlay: bool) -> Self {
        self.overlay = overlay;
        self
    }

    /// Push.
    pub fn push(&mut self, child: UINode) -> &mut Self {
        self.children.push(child);
        self
    }

    /// Total node count, including this node.
    pub fn node_count(&self) -> usize {
        1 + self.children.iter().map(UINode::node_count).sum::<usize>()
    }

    /// Cheap structural fingerprint: node count plus child counts, mixed in
    /// pre-order. Used to detect when the cached tree must be rebuilt.
    pub fn shape_hash(&self) -> u64 {
        fn mix(hash: &mut u64, value: u64) {
            *hash ^= value.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            *hash = hash.rotate_left(27).wrapping_mul(0x85EB_CA6B);
        }
        fn walk(node: &UINode, hash: &mut u64) {
            mix(hash, node.children.len() as u64 + 1);
            for child in &node.children {
                walk(child, hash);
            }
        }
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        walk(self, &mut hash);
        hash
    }
}

/// An absolute rectangle in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UIRect {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl UIRect {
    /// Center.
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.width * 0.5, self.y + self.height * 0.5]
    }

    /// Contains.
    pub fn contains(&self, point: [f32; 2]) -> bool {
        point[0] >= self.x
            && point[0] <= self.x + self.width
            && point[1] >= self.y
            && point[1] <= self.y + self.height
    }
}

/// Computed rectangles in pre-order (root first, then depth-first children).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UILayout {
    /// Rects.
    pub rects: Vec<UIRect>,
}

impl UILayout {
    /// Root.
    pub fn root(&self) -> Option<UIRect> {
        self.rects.first().copied()
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.rects.len()
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// Get.
    pub fn get(&self, index: usize) -> Option<UIRect> {
        self.rects.get(index).copied()
    }
}
