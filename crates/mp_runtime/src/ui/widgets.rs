//! Interactive widget state, events and a fixed-capacity widget set.
//!
//! Nothing here allocates: states live in one array, and events are written to
//! a caller-owned sink with a fixed size.

use mp_ui::UIRect;

pub use mp_schema::MAX_WIDGET_NAME_BYTES;

/// Maximum widgets per tree.
pub const MAX_WIDGETS: usize = mp_schema::MAX_UI_WIDGETS;
/// Maximum events buffered per frame.
pub const MAX_WIDGET_EVENTS: usize = 64;
/// Maximum label bytes kept per widget/text (build-time truncation).
pub const MAX_LABEL_BYTES: usize = mp_schema::MAX_UI_LABEL_BYTES;
/// Maximum text nodes remembered for rendering.
pub const MAX_TEXTS: usize = mp_schema::MAX_UI_TEXTS;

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

    /// Borrow as string.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Fixed-capacity widget name for a stable UI handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameBuf {
    buf: [u8; MAX_WIDGET_NAME_BYTES],
    len: u8,
}

impl Default for NameBuf {
    fn default() -> Self {
        Self {
            buf: [0; MAX_WIDGET_NAME_BYTES],
            len: 0,
        }
    }
}

impl NameBuf {
    /// Store `text`, truncating at a UTF-8 char boundary.
    pub fn set(&mut self, text: &str) {
        let mut end = text.len().min(MAX_WIDGET_NAME_BYTES);
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        self.buf[..end].copy_from_slice(&text.as_bytes()[..end]);
        self.len = end as u8;
    }

    /// Borrow as string.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// One remembered `Text` node (render-only; not hittable).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextSlot {
    /// Node.
    pub node: u16,
    /// Text.
    pub text: LabelBuf,
    /// Whether multi-line word wrapping is enabled.
    pub wrap: bool,
}

/// Behaviour of a widget slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetKind {
    /// Button variant.
    Button,
    /// Toggle variant.
    Toggle,
    /// Slider variant.
    Slider,
    /// Scroll container variant.
    ScrollContainer,
    /// Image variant.
    Image,
    /// Modal variant.
    Modal,
    /// Progress bar variant.
    ProgressBar,
    /// Gauge variant.
    Gauge,
    /// Badge variant.
    Badge,
    /// Radial dial variant.
    RadialDial,
    /// Panel variant.
    Panel,
}

/// Optional SDF rounded-card and drop-shadow style for container panels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CardStyle {
    /// Has fill.
    pub has_fill: bool,
    /// Fill.
    pub fill: [f32; 4],
    /// Corner radius.
    pub corner_radius: f32,
    /// Has border.
    pub has_border: bool,
    /// Border.
    pub border: [f32; 4],
    /// Border width.
    pub border_width: f32,
    /// Shadow offset.
    pub shadow_offset: [f32; 2],
    /// Shadow feather.
    /// Optional authored shadow feather override (`None` falls back to theme).
    pub shadow_feather: Option<f32>,
    /// Shadow strength.
    pub shadow_strength: f32,
}

/// Resolved sprite state for an [`WidgetKind::Image`] widget.
///
/// The authored sprite/atlas names are kept until [`crate::ui::ui_tree_for`]
/// resolves them against the app's baked atlases, which fills `uv`, `slot` and
/// `size`. Unresolved images draw nothing, so a typo degrades to an empty box
/// instead of a crash.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageState {
    /// Sprite.
    pub sprite: LabelBuf,
    /// Atlas.
    pub atlas: LabelBuf,
    /// Normalized `[u0, v0, u1, v1]`; all zero until resolved.
    pub uv: [f32; 4],
    /// Renderer texture slot (0 = white texture).
    pub slot: u32,
    /// Source frame size in pixels.
    pub size: [f32; 2],
    /// Tint.
    pub tint: [f32; 4],
    /// Whether resolved is enabled.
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
/// Button state.
pub struct ButtonState {
    /// Whether pressed is enabled.
    pub pressed: bool,
    /// Authored disabled metadata; the widget slot's `disabled` is the live interaction gate.
    pub disabled: bool,
    /// Icon side length in canvas pixels (`0.0` auto-fits to button height).
    pub icon_size: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
/// Toggle state.
pub struct ToggleState {
    /// Whether on is enabled.
    pub on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Slider state.
pub struct SliderState {
    /// Value.
    pub value: f32,
    /// Minimum.
    pub min: f32,
    /// Maximum.
    pub max: f32,
    /// Detents.
    pub detents: u16,
}

impl Default for SliderState {
    fn default() -> Self {
        Self {
            value: 0.0,
            min: 0.0,
            max: 1.0,
            detents: 0,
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

    /// Clamp `value` to the range and snap to the nearest detent when stepped.
    pub fn snap(&self, value: f32) -> f32 {
        let (low, high) = (self.min.min(self.max), self.min.max(self.max));
        let clamped = if low <= high {
            if value < low {
                low
            } else if value > high {
                high
            } else {
                value
            }
        } else {
            value
        };
        if self.detents <= 1
            || !value.is_finite()
            || !self.min.is_finite()
            || !self.max.is_finite()
            || self.max <= self.min
        {
            return clamped;
        }
        let span = self.max - self.min;
        let t = ((clamped - self.min) / span).clamp(0.0, 1.0);
        let last = f32::from(self.detents - 1);
        self.min + span * (t * last).round() / last
    }

    /// Index of the nearest detent, or `None` for continuous ranges.
    pub fn detent_index(&self, value: f32) -> Option<i32> {
        if self.detents <= 1
            || !value.is_finite()
            || !self.min.is_finite()
            || !self.max.is_finite()
            || self.max <= self.min
        {
            return None;
        }
        let low = self.min.min(self.max);
        let high = self.max.max(self.min);
        let clamped = if low <= high {
            value.clamp(low, high)
        } else {
            value
        };
        let t = ((clamped - self.min) / (self.max - self.min)).clamp(0.0, 1.0);
        let last = f32::from(self.detents - 1);
        Some((t * last).round() as i32)
    }

    /// Map a pointer position to a value by angle around `rect.center()`
    /// (0 at 12 o'clock, increasing clockwise), or `None` at the exact centre.
    pub fn value_at_angle(&self, rect: UIRect, point: [f32; 2]) -> Option<f32> {
        let center = rect.center();
        let dx = point[0] - center[0];
        let dy = point[1] - center[1];
        if dx * dx + dy * dy <= f32::EPSILON {
            return None;
        }
        let turns = dx.atan2(-dy) / std::f32::consts::TAU;
        let t = turns.rem_euclid(1.0);
        Some(self.min + (self.max - self.min) * t)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
/// Scroll state.
pub struct ScrollState {
    /// Offset.
    pub offset: f32,
    /// Pixels per 60 Hz tick; inertia scales by dt * 60 and damps by 0.92^ticks.
    pub velocity: f32,
    /// Maximum offset.
    pub max_offset: f32,
    /// Whether dragging is enabled.
    pub dragging: bool,
    /// Last Y.
    pub last_y: f32,
    /// Last in microseconds.
    pub last_us: u64,
}

/// One widget and its state.
#[derive(Clone, Copy, Debug)]
pub struct WidgetSlot {
    /// Kind.
    pub kind: WidgetKind,
    /// Node index in the layout (pre-order).
    pub node: u16,
    /// Button.
    pub button: ButtonState,
    /// Toggle.
    pub toggle: ToggleState,
    /// Slider.
    pub slider: SliderState,
    /// Scroll.
    pub scroll: ScrollState,
    /// Authored label (button/toggle), truncated to `MAX_LABEL_BYTES`.
    pub label: LabelBuf,
    /// Resolved sprite for an `Image` widget.
    pub image: ImageState,
    /// Optional stable widget name.
    pub name: NameBuf,
    /// Runtime subtree disable flag.
    pub disabled: bool,
    /// Whether a value widget draws its compact numeric value.
    pub show_value: bool,
    /// Optional SDF card/shadow styling for `WidgetKind::Panel`.
    pub card: CardStyle,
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
            name: NameBuf::default(),
            disabled: false,
            show_value: false,
            card: CardStyle::default(),
        }
    }
}

/// One event produced by a widget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WidgetEvent {
    /// Button click event.
    Click {
        /// Widget.
        widget: u16,
    },
    /// Toggle value changed event.
    ToggleChanged {
        /// Widget.
        widget: u16,
        /// Whether on is enabled.
        on: bool,
    },
    /// Slider value changed event.
    SliderChanged {
        /// Widget.
        widget: u16,
        /// Value.
        value: f32,
    },
    /// Step/detent tick event.
    DetentTick {
        /// Widget.
        widget: u16,
    },
    /// Scroll offset changed event.
    ScrollChanged {
        /// Widget.
        widget: u16,
        /// Offset.
        offset: f32,
    },
    /// Modal overlay dismissed event.
    ModalDismissed {
        /// Widget.
        widget: u16,
    },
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
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            events: [WidgetEvent::Click { widget: 0 }; MAX_WIDGET_EVENTS],
            len: 0,
            dropped_events: 0,
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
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

    /// Get.
    pub fn get(&self, index: usize) -> Option<WidgetEvent> {
        self.as_slice().get(index).copied()
    }

    /// Iter.
    pub fn iter(&self) -> impl Iterator<Item = WidgetEvent> + '_ {
        self.as_slice().iter().copied()
    }

    /// Borrow as slice.
    pub fn as_slice(&self) -> &[WidgetEvent] {
        &self.events[..self.len]
    }
}
