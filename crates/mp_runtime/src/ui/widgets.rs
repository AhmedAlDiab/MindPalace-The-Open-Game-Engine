//! Interactive widget state, events and a fixed-capacity widget set.
//!
//! Nothing here allocates: states live in one array, and events are written to
//! a caller-owned sink with a fixed size.

use mp_ui::UIRect;

/// Maximum widgets per tree.
pub const MAX_WIDGETS: usize = 64;
/// Maximum events buffered per frame.
pub const MAX_WIDGET_EVENTS: usize = 64;
/// Maximum label bytes kept per widget/text (build-time truncation).
pub const MAX_LABEL_BYTES: usize = 96;
/// Maximum text nodes remembered for rendering.
pub const MAX_TEXTS: usize = 32;

/// Fixed-capacity label stored at build time (never allocates per frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelBuf {
    bytes: [u8; MAX_LABEL_BYTES],
    len: u8,
}

impl Default for LabelBuf {
    fn default() -> Self {
        Self {
            bytes: [0; MAX_LABEL_BYTES],
            len: 0,
        }
    }
}

impl LabelBuf {
    /// Store `text`, truncating at a UTF-8 char boundary.
    pub fn set(&mut self, text: &str) {
        let mut end = text.len().min(MAX_LABEL_BYTES);
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        self.bytes[..end].copy_from_slice(&text.as_bytes()[..end]);
        self.len = end as u8;
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// One remembered `Text` node (render-only; not hittable).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextSlot {
    pub node: u16,
    pub text: LabelBuf,
}

/// Behaviour of a widget slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetKind {
    Button,
    Toggle,
    Slider,
    ScrollContainer,
    Image,
    Modal,
}

/// Resolved sprite state for an [`WidgetKind::Image`] widget.
///
/// The authored sprite/atlas names are kept until [`crate::ui::ui_tree_for`]
/// resolves them against the app's baked atlases, which fills `uv`, `slot` and
/// `size`. Unresolved images draw nothing, so a typo degrades to an empty box
/// instead of a crash.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageState {
    pub sprite: LabelBuf,
    pub atlas: LabelBuf,
    /// Normalized `[u0, v0, u1, v1]`; all zero until resolved.
    pub uv: [f32; 4],
    /// Renderer texture slot (0 = white texture).
    pub slot: u32,
    /// Source frame size in pixels.
    pub size: [f32; 2],
    pub tint: [f32; 4],
    pub resolved: bool,
}

impl Default for ImageState {
    fn default() -> Self {
        Self {
            sprite: LabelBuf::default(),
            atlas: LabelBuf::default(),
            uv: [0.0; 4],
            slot: 0,
            size: [0.0; 2],
            tint: [1.0; 4],
            resolved: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ButtonState {
    pub pressed: bool,
    pub disabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToggleState {
    pub on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderState {
    pub value: f32,
    pub min: f32,
    pub max: f32,
}

impl Default for SliderState {
    fn default() -> Self {
        Self {
            value: 0.0,
            min: 0.0,
            max: 1.0,
        }
    }
}

impl SliderState {
    /// Map a horizontal position inside `rect` to the slider range.
    pub fn value_at(&self, rect: UIRect, x: f32) -> f32 {
        let width = rect.width.max(1.0);
        let t = ((x - rect.x) / width).clamp(0.0, 1.0);
        self.min + (self.max - self.min) * t
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollState {
    pub offset: f32,
    /// Pixels per 60 Hz tick; inertia scales by dt * 60 and damps by 0.92^ticks.
    pub velocity: f32,
    pub max_offset: f32,
    pub dragging: bool,
    pub last_y: f32,
    pub last_us: u64,
}

/// One widget and its state.
#[derive(Clone, Copy, Debug)]
pub struct WidgetSlot {
    pub kind: WidgetKind,
    /// Node index in the layout (pre-order).
    pub node: u16,
    pub button: ButtonState,
    pub toggle: ToggleState,
    pub slider: SliderState,
    pub scroll: ScrollState,
    /// Authored label (button/toggle), truncated to `MAX_LABEL_BYTES`.
    pub label: LabelBuf,
    /// Resolved sprite for an `Image` widget.
    pub image: ImageState,
}

impl WidgetSlot {
    /// An idle slot of `kind` for layout `node`.
    pub(super) fn new(kind: WidgetKind, node: u16) -> Self {
        Self {
            kind,
            node,
            button: ButtonState::default(),
            toggle: ToggleState::default(),
            slider: SliderState::default(),
            scroll: ScrollState::default(),
            label: LabelBuf::default(),
            image: ImageState::default(),
        }
    }
}

/// One event produced by a widget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WidgetEvent {
    Click { widget: u16 },
    ToggleChanged { widget: u16, on: bool },
    SliderChanged { widget: u16, value: f32 },
    ScrollChanged { widget: u16, offset: f32 },
    ModalDismissed { widget: u16 },
}

/// Fixed-capacity event buffer.
#[derive(Clone, Debug)]
pub struct WidgetEventSink {
    events: [WidgetEvent; MAX_WIDGET_EVENTS],
    len: usize,
    dropped_events: u32,
}

impl Default for WidgetEventSink {
    fn default() -> Self {
        Self::new()
    }
}

impl WidgetEventSink {
    pub fn new() -> Self {
        Self {
            events: [WidgetEvent::Click { widget: 0 }; MAX_WIDGET_EVENTS],
            len: 0,
            dropped_events: 0,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Total rejected events over this sink's lifetime; `clear` only drains it.
    pub fn dropped_events(&self) -> u32 {
        self.dropped_events
    }

    /// Add an event. Returns `false` when the buffer is full.
    pub fn push(&mut self, event: WidgetEvent) -> bool {
        if self.len >= MAX_WIDGET_EVENTS {
            self.dropped_events = self.dropped_events.saturating_add(1);
            return false;
        }
        self.events[self.len] = event;
        self.len += 1;
        true
    }

    pub fn get(&self, index: usize) -> Option<WidgetEvent> {
        self.as_slice().get(index).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = WidgetEvent> + '_ {
        self.as_slice().iter().copied()
    }

    pub fn as_slice(&self) -> &[WidgetEvent] {
        &self.events[..self.len]
    }
}
