//! Widget table: fixed-capacity slots, drag routing and inertia.

use mp_ui::UIRect;

use super::overlays::{ModalEntry, ModalStack};
#[cfg(test)]
use super::widgets::SliderState;
use super::widgets::{
    LabelBuf, MAX_TEXTS, MAX_WIDGET_NAME_BYTES, NameBuf, TextSlot, WidgetEvent, WidgetEventSink,
    WidgetKind,
};
use crate::TouchPhase;

pub use super::widgets::{MAX_WIDGETS, WidgetSlot};

/// Maximum named UI nodes remembered per tree.
pub const MAX_NAMED_NODES: usize = mp_schema::MAX_UI_NAMED_NODES;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
/// Named node.
pub struct NamedNode {
    /// Name.
    pub name: NameBuf,
    /// Node.
    pub node: u16,
}

/// Fixed-capacity widget table.
#[derive(Clone, Debug)]
pub struct WidgetSet {
    slots: Box<[WidgetSlot]>,
    len: usize,
    drag: Option<u16>,
    modal_stack: ModalStack,
    texts: Box<[TextSlot]>,
    sizes: Box<[Option<f32>]>,
    texts_len: usize,
    /// Widgets the build could not register because the table was full.
    dropped: usize,
    dropped_events: u32,
    truncated_labels: u32,
    dropped_texts: usize,
    /// Set when a scroll offset changed; the tree rebuilds hit targets.
    scroll_dirty: bool,
    named: Box<[NamedNode]>,
    named_len: usize,
    dropped_names: usize,
}

impl Default for WidgetSet {
    fn default() -> Self {
        Self::new()
    }
}

impl WidgetSet {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            slots: vec![WidgetSlot::new(WidgetKind::Button, 0); MAX_WIDGETS].into_boxed_slice(),
            len: 0,
            drag: None,
            modal_stack: ModalStack::new(),
            texts: vec![TextSlot::default(); MAX_TEXTS].into_boxed_slice(),
            sizes: vec![None; MAX_TEXTS].into_boxed_slice(),
            texts_len: 0,
            dropped: 0,
            dropped_events: 0,
            truncated_labels: 0,
            dropped_texts: 0,
            scroll_dirty: false,
            named: vec![NamedNode::default(); MAX_NAMED_NODES].into_boxed_slice(),
            named_len: 0,
            dropped_names: 0,
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.len = 0;
        self.drag = None;
        self.modal_stack.clear();
        self.texts_len = 0;
        self.dropped = 0;
        self.dropped_events = 0;
        self.truncated_labels = 0;
        self.dropped_texts = 0;
        self.scroll_dirty = false;
        self.named_len = 0;
        self.dropped_names = 0;
    }

    /// Widgets dropped because the fixed table was full (`MAX_WIDGETS`).
    pub fn dropped_widgets(&self) -> usize {
        self.dropped
    }

    /// Events this table could not deliver since construction or `clear`.
    pub fn dropped_events(&self) -> u32 {
        self.dropped_events
    }

    /// Truncated labels.
    pub fn truncated_labels(&self) -> u32 {
        self.truncated_labels
    }

    /// Dropped texts.
    pub fn dropped_texts(&self) -> usize {
        self.dropped_texts
    }

    pub(super) fn authored_label(&mut self, text: &str) -> LabelBuf {
        let mut label = LabelBuf::default();
        label.set(text);
        if label.as_str().len() < text.len() {
            self.truncated_labels = self.truncated_labels.saturating_add(1);
        }
        label
    }

    /// Remember a `Text` node's string for rendering. Build-time only.
    pub fn push_text(&mut self, node: u16, text: &str) {
        self.push_sized_text(node, text, None);
    }
    /// Text size.
    pub fn text_size(&self, node: u16) -> Option<f32> {
        self.texts[..self.texts_len]
            .iter()
            .position(|t| t.node == node)
            .and_then(|i| self.sizes[i])
    }
    /// Whether multi-line word wrapping is enabled for a `Text` node.
    pub fn text_wrap(&self, node: u16) -> bool {
        self.texts[..self.texts_len]
            .iter()
            .find(|t| t.node == node)
            .is_some_and(|t| t.wrap)
    }
    /// Texts.
    pub fn texts(&self) -> &[TextSlot] {
        &self.texts[..self.texts_len]
    }
    pub(super) fn push_sized_text(&mut self, node: u16, text: &str, size: Option<f32>) {
        self.push_sized_wrapped_text(node, text, size, false);
    }
    pub(super) fn push_sized_wrapped_text(
        &mut self,
        node: u16,
        text: &str,
        size: Option<f32>,
        wrap: bool,
    ) {
        let label = self.authored_label(text);
        if self.texts_len < MAX_TEXTS {
            self.sizes[self.texts_len] = size;
            self.texts[self.texts_len] = TextSlot {
                node,
                text: label,
                wrap,
            };
            self.texts_len += 1;
        } else {
            self.dropped_texts = self.dropped_texts.saturating_add(1);
        }
    }

    pub(super) fn set_text(&mut self, node: u16, text: &str) -> bool {
        let Some(i) = self.texts().iter().position(|slot| slot.node == node) else {
            return false;
        };
        self.texts[i].text = self.authored_label(text);
        true
    }

    /// Current string for a `Text` node, if remembered.
    pub fn text_for_node(&self, node: u16) -> Option<&str> {
        self.texts[..self.texts_len]
            .iter()
            .find(|slot| slot.node == node)
            .map(|slot| slot.text.as_str())
            .filter(|text| !text.is_empty())
    }

    /// Take the scroll-dirty flag (offset moved this frame).
    pub fn take_scroll_dirty(&mut self) -> bool {
        let dirty = self.scroll_dirty;
        self.scroll_dirty = false;
        dirty
    }

    pub(super) fn register_name(&mut self, name: &str, node: u16) -> bool {
        if name.is_empty() {
            return false;
        }
        if name.len() > MAX_WIDGET_NAME_BYTES {
            self.dropped_names = self.dropped_names.saturating_add(1);
            return false;
        }
        if self.named[..self.named_len]
            .iter()
            .any(|entry| entry.name.as_str() == name)
        {
            return true;
        }
        if self.named_len >= MAX_NAMED_NODES {
            self.dropped_names = self.dropped_names.saturating_add(1);
            return false;
        }
        let mut buf = NameBuf::default();
        buf.set(name);
        self.named[self.named_len] = NamedNode { name: buf, node };
        self.named_len += 1;
        true
    }

    pub(super) fn node_for_name(&self, name: &str) -> Option<u16> {
        self.named[..self.named_len]
            .iter()
            .find(|entry| entry.name.as_str() == name)
            .map(|entry| entry.node)
    }

    /// Borrow the actual registered name table, including render-only nodes.
    pub(super) fn named_nodes(&self) -> &[NamedNode] {
        &self.named[..self.named_len]
    }

    pub(super) fn widget_for_name(&self, name: &str) -> Option<u16> {
        self.node_for_name(name)
            .and_then(|node| self.widget_for_node(node))
    }

    /// Name for node.
    pub fn name_for_node(&self, node: u16) -> Option<&str> {
        self.named[..self.named_len]
            .iter()
            .find(|entry| entry.node == node)
            .map(|entry| entry.name.as_str())
    }

    /// Name for widget.
    pub fn name_for_widget(&self, widget: u16) -> Option<&str> {
        self.slot(widget)
            .and_then(|slot| self.name_for_node(slot.node))
    }

    /// Dropped names.
    pub fn dropped_names(&self) -> usize {
        self.dropped_names
    }

    pub(super) fn fits_badges(&self, count: usize) -> bool {
        self.len + count <= MAX_WIDGETS
            && self.named_len + count <= MAX_NAMED_NODES
            && self.dropped_names == 0
    }

    /// Dynamic badges are a named, non-interactive suffix of both tables.
    /// No drag, capture, modal or authored index can refer into this suffix.
    pub(super) fn remove_badge(&mut self, from_end: usize) {
        let widget = self.len - from_end;
        let name = self.named_len - from_end;
        self.slots.copy_within(widget + 1..self.len, widget);
        self.named.copy_within(name + 1..self.named_len, name);
        self.len -= 1;
        self.named_len -= 1;
        for slot in &mut self.slots[widget..self.len] {
            slot.node -= 1;
        }
        for entry in &mut self.named[name..self.named_len] {
            entry.node -= 1;
        }
    }

    pub(super) fn set_label(&mut self, widget: u16, text: &str) -> bool {
        let Some(slot) = self.slot_mut(widget) else {
            return false;
        };
        if !matches!(
            slot.kind,
            WidgetKind::Button | WidgetKind::Toggle | WidgetKind::Badge
        ) {
            return false;
        }
        slot.label.set(text);
        let truncated = slot.label.as_str().len() < text.len();
        if truncated {
            self.truncated_labels = self.truncated_labels.saturating_add(1);
        }
        true
    }

    pub(super) fn set_toggle(&mut self, widget: u16, on: bool) -> bool {
        let Some(slot) = self.slot_mut(widget) else {
            return false;
        };
        if slot.kind != WidgetKind::Toggle {
            return false;
        }
        slot.toggle.on = on;
        true
    }

    pub(super) fn set_slider(&mut self, widget: u16, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let Some(slot) = self.slot_mut(widget) else {
            return false;
        };
        if !matches!(
            slot.kind,
            WidgetKind::Slider
                | WidgetKind::ProgressBar
                | WidgetKind::Gauge
                | WidgetKind::RadialDial
        ) {
            return false;
        }
        slot.slider.value = slot.slider.snap(value);
        true
    }

    pub(super) fn set_scroll_offset(&mut self, widget: u16, offset: f32) -> bool {
        if !offset.is_finite() {
            return false;
        }
        let Some(slot) = self.slot_mut(widget) else {
            return false;
        };
        if slot.kind != WidgetKind::ScrollContainer {
            return false;
        }
        let clamped = offset.clamp(0.0, slot.scroll.max_offset.max(0.0));
        if (clamped - slot.scroll.offset).abs() > f32::EPSILON {
            slot.scroll.offset = clamped;
            slot.scroll.velocity = 0.0;
            self.scroll_dirty = true;
        }
        true
    }

    pub(super) fn set_modal_with_exclusive(
        &mut self,
        widget: u16,
        open: bool,
        exclusive: bool,
    ) -> bool {
        let Some(slot) = self.slot(widget) else {
            return false;
        };
        if slot.kind != WidgetKind::Modal {
            return false;
        }
        if open {
            if exclusive {
                self.modal_stack.clear();
            }
            self.open_modal(widget);
            self.modal_is_open(widget)
        } else {
            self.modal_stack.remove(widget);
            true
        }
    }

    pub(super) fn set_disabled_range(&mut self, start: u16, end: u16, disabled: bool) -> bool {
        let mut matched = false;
        for (idx, slot) in self.slots[..self.len].iter_mut().enumerate() {
            if slot.node >= start
                && slot.node < end
                && matches!(
                    slot.kind,
                    WidgetKind::Button
                        | WidgetKind::Toggle
                        | WidgetKind::Slider
                        | WidgetKind::ScrollContainer
                        | WidgetKind::RadialDial
                        | WidgetKind::ProgressBar
                        | WidgetKind::Gauge
                        | WidgetKind::Badge
                )
            {
                slot.disabled = disabled;
                if disabled {
                    slot.button.pressed = false;
                    slot.scroll.dragging = false;
                    slot.scroll.velocity = 0.0;
                    if self.drag == Some(idx as u16) {
                        self.drag = None;
                    }
                }
                matched = true;
            }
        }
        matched
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Register a widget. Returns its index, or `None` when the table is full.
    ///
    /// A full table counts the drop instead of ignoring it, so diagnostics can
    /// warn about the widgets an authored screen lost.
    pub fn push(&mut self, kind: WidgetKind, node: u16) -> Option<u16> {
        if self.len >= MAX_WIDGETS {
            self.dropped += 1;
            return None;
        }
        self.slots[self.len] = WidgetSlot::new(kind, node);
        let index = self.len as u16;
        self.len += 1;
        if kind == WidgetKind::Modal {
            // Subtree end is filled in by the hit rebuild walk.
            self.modal_stack.push(index, node, node);
        }
        Some(index)
    }

    /// Slot.
    pub fn slot(&self, widget: u16) -> Option<&WidgetSlot> {
        self.slots[..self.len].get(widget as usize)
    }

    /// Slot mut.
    pub fn slot_mut(&mut self, widget: u16) -> Option<&mut WidgetSlot> {
        self.slots[..self.len].get_mut(widget as usize)
    }

    /// Widget that owns `node`, if any. Slots are ascending by node, so this
    /// is a binary search instead of a scan.
    pub fn widget_for_node(&self, node: u16) -> Option<u16> {
        let index = self.slots[..self.len].partition_point(|slot| slot.node < node);
        (self.slots[..self.len].get(index)?.node == node).then_some(index as u16)
    }

    /// Open (push) a modal widget onto the stack.
    pub fn open_modal(&mut self, widget: u16) {
        if self.modal_stack.contains(widget) {
            return;
        }
        let start = self.slot(widget).map_or(0, |slot| slot.node);
        self.modal_stack.push(widget, start, start);
    }

    /// Modal.
    pub fn modal(&self) -> Option<u16> {
        self.modal_stack.top().map(|entry| entry.widget)
    }

    /// Modal is open.
    pub fn modal_is_open(&self, widget: u16) -> bool {
        self.modal_stack.contains(widget)
    }

    /// Top modal stack entry (widget + subtree node range), if any.
    pub fn modal_entry(&self) -> Option<ModalEntry> {
        self.modal_stack.top()
    }

    /// Modal stack mut.
    pub fn modal_stack_mut(&mut self) -> &mut ModalStack {
        &mut self.modal_stack
    }

    /// Close the top modal and report it. Returns `false` when none open.
    pub fn dismiss_modal(&mut self, sink: &mut WidgetEventSink) -> bool {
        let Some(entry) = self.modal_stack.pop() else {
            return false;
        };
        if !sink.push(WidgetEvent::ModalDismissed {
            widget: entry.widget,
        }) {
            self.dropped_events = self.dropped_events.saturating_add(1);
        }
        true
    }

    /// Route one touch sample. `rect` is the widget's laid-out rectangle.
    /// The slot's live disabled flag gates input; disabled touches remain consumed.
    pub fn touch(
        &mut self,
        widget: u16,
        point: [f32; 2],
        rect: UIRect,
        phase: TouchPhase,
        timestamp_us: u64,
        sink: &mut WidgetEventSink,
    ) -> bool {
        let dropped_before = sink.dropped_events();
        let Some(slot) = self.slot_mut(widget) else {
            return false;
        };
        let mut scroll_moved = false;
        let handled = match (slot.kind, phase) {
            (WidgetKind::Button, TouchPhase::Down) => {
                slot.button.pressed = !slot.disabled && rect.contains(point);
                true
            }
            (WidgetKind::Button, TouchPhase::Up) => {
                let clicked = slot.button.pressed && rect.contains(point) && !slot.disabled;
                slot.button.pressed = false;
                if clicked {
                    sink.push(WidgetEvent::Click { widget });
                }
                true
            }
            (WidgetKind::Button, TouchPhase::Cancel) => {
                slot.button.pressed = false;
                true
            }
            (WidgetKind::Toggle, TouchPhase::Down) => {
                slot.button.pressed = !slot.disabled && rect.contains(point);
                true
            }
            (WidgetKind::Toggle, TouchPhase::Cancel) => {
                slot.button.pressed = false;
                true
            }
            (WidgetKind::Toggle, TouchPhase::Up) => {
                let pressed = std::mem::take(&mut slot.button.pressed);
                if pressed && rect.contains(point) && !slot.disabled {
                    slot.toggle.on = !slot.toggle.on;
                    sink.push(WidgetEvent::ToggleChanged {
                        widget,
                        on: slot.toggle.on,
                    });
                }
                true
            }
            (WidgetKind::Slider, TouchPhase::Down | TouchPhase::Move) => {
                if !slot.disabled {
                    let raw = slot.slider.value_at(rect, point[0]);
                    let value = slot.slider.snap(raw);
                    let old_index = slot.slider.detent_index(slot.slider.value);
                    if (value - slot.slider.value).abs() > f32::EPSILON {
                        slot.slider.value = value;
                        sink.push(WidgetEvent::SliderChanged { widget, value });
                        if slot.slider.detent_index(value) != old_index {
                            sink.push(WidgetEvent::DetentTick { widget });
                        }
                    }
                    self.drag = Some(widget);
                }
                true
            }
            (WidgetKind::Slider, TouchPhase::Up | TouchPhase::Cancel) => {
                self.drag = None;
                true
            }
            (WidgetKind::RadialDial, TouchPhase::Down | TouchPhase::Move) => {
                if !slot.disabled {
                    if let Some(raw) = slot.slider.value_at_angle(rect, point) {
                        let value = slot.slider.snap(raw);
                        let old_index = slot.slider.detent_index(slot.slider.value);
                        if (value - slot.slider.value).abs() > f32::EPSILON {
                            slot.slider.value = value;
                            sink.push(WidgetEvent::SliderChanged { widget, value });
                            if slot.slider.detent_index(value) != old_index {
                                sink.push(WidgetEvent::DetentTick { widget });
                            }
                        }
                    }
                    self.drag = Some(widget);
                }
                true
            }
            (WidgetKind::RadialDial, TouchPhase::Up | TouchPhase::Cancel) => {
                self.drag = None;
                true
            }
            (WidgetKind::ScrollContainer, TouchPhase::Down) => {
                if !slot.disabled {
                    slot.scroll.dragging = true;
                    slot.scroll.last_y = point[1];
                    slot.scroll.last_us = timestamp_us;
                    slot.scroll.velocity = 0.0;
                    self.drag = Some(widget);
                }
                true
            }
            (WidgetKind::ScrollContainer, TouchPhase::Move) => {
                if slot.disabled {
                    slot.scroll.dragging = false;
                    self.drag = None;
                    true
                } else if !slot.scroll.dragging {
                    false
                } else {
                    let delta = slot.scroll.last_y - point[1];
                    slot.scroll.last_y = point[1];
                    let offset =
                        (slot.scroll.offset + delta).clamp(0.0, slot.scroll.max_offset.max(0.0));
                    slot.scroll.velocity = if timestamp_us > slot.scroll.last_us {
                        let dt_us = (timestamp_us - slot.scroll.last_us).clamp(1_000, 100_000);
                        delta / (dt_us as f32 * 1e-6) / 60.0
                    } else {
                        delta
                    };
                    slot.scroll.last_us = timestamp_us;
                    if (offset - slot.scroll.offset).abs() > f32::EPSILON {
                        slot.scroll.offset = offset;
                        scroll_moved = true;
                        sink.push(WidgetEvent::ScrollChanged { widget, offset });
                    }
                    true
                }
            }
            (WidgetKind::ScrollContainer, TouchPhase::Up | TouchPhase::Cancel) => {
                slot.scroll.dragging = false;
                self.drag = None;
                true
            }
            (WidgetKind::Modal, _) => true,
            _ => false,
        };
        if scroll_moved {
            self.scroll_dirty = true;
        }
        self.dropped_events = self
            .dropped_events
            .saturating_add(sink.dropped_events().saturating_sub(dropped_before));
        handled
    }

    /// Inertia and clamping for scroll containers.
    pub fn step_scroll(&mut self, dt: f32) {
        let mut moved = false;
        for slot in &mut self.slots[..self.len] {
            if slot.kind != WidgetKind::ScrollContainer || slot.scroll.dragging || slot.disabled {
                continue;
            }
            if slot.scroll.velocity.abs() < 1.0 {
                slot.scroll.velocity = 0.0;
                continue;
            }
            let ticks = dt.max(0.0) * 60.0;
            let decay = 0.92_f64.powf(f64::from(ticks));
            let distance = slot.scroll.velocity * ((1.0 - decay) / (1.0 - 0.92)) as f32;
            let next = (slot.scroll.offset + distance).clamp(0.0, slot.scroll.max_offset.max(0.0));
            if (next - slot.scroll.offset).abs() > f32::EPSILON {
                slot.scroll.offset = next;
                moved = true;
            }
            slot.scroll.velocity *= decay as f32;
        }
        if moved {
            self.scroll_dirty = true;
        }
    }

    /// Scroll offset of one widget, used by the renderer for clipping.
    pub fn scroll_offset(&self, widget: u16) -> f32 {
        self.slot(widget)
            .map(|slot| slot.scroll.offset)
            .unwrap_or(0.0)
    }
}

#[cfg(test)]
#[path = "set_tests.rs"]
mod tests;
