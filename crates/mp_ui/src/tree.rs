//! UI tree data model: styles, nodes and computed rectangles.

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

    pub fn with_margin(mut self, margin: [f32; 4]) -> Self {
        self.margin = margin;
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
    /// When true, the node and its whole subtree are hidden from layout
    /// (`Display::None`), rendering and hit-testing.
    pub hidden: bool,
}

impl UINode {
    pub fn new(style: UIStyle) -> Self {
        Self {
            style,
            children: Vec::new(),
            hidden: false,
        }
    }

    pub fn leaf(width: f32, height: f32) -> Self {
        Self::new(UIStyle::sized(width, height))
    }

    pub fn with_children(style: UIStyle, children: Vec<UINode>) -> Self {
        Self {
            style,
            children,
            hidden: false,
        }
    }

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
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl UIRect {
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.width * 0.5, self.y + self.height * 0.5]
    }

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

    pub fn get(&self, index: usize) -> Option<UIRect> {
        self.rects.get(index).copied()
    }
}
