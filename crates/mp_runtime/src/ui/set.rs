//! Widget table: fixed-capacity slots, drag routing and inertia.

use mp_ui::UIRect;

use super::overlays::{ModalEntry, ModalStack};
#[cfg(test)]
use super::widgets::SliderState;
use super::widgets::{LabelBuf, MAX_TEXTS, TextSlot, WidgetEvent, WidgetEventSink, WidgetKind};
use crate::TouchPhase;

pub use super::widgets::{MAX_WIDGETS, WidgetSlot};

/// Fixed-capacity widget table.
#[derive(Clone, Debug)]
pub struct WidgetSet {
    slots: [WidgetSlot; MAX_WIDGETS],
    len: usize,
    drag: Option<u16>,
    modal_stack: ModalStack,
    texts: [TextSlot; MAX_TEXTS],
    sizes: [Option<f32>; MAX_TEXTS],
    texts_len: usize,
    /// Widgets the build could not register because the table was full.
    dropped: usize,
    dropped_events: u32,
    truncated_labels: u32,
    dropped_texts: usize,
    /// Set when a scroll offset changed; the tree rebuilds hit targets.
    scroll_dirty: bool,
}

impl Default for WidgetSet {
    fn default() -> Self {
        Self::new()
    }
}

impl WidgetSet {
    pub fn new() -> Self {
        Self {
            slots: [WidgetSlot::new(WidgetKind::Button, 0); MAX_WIDGETS],
            len: 0,
            drag: None,
            modal_stack: ModalStack::new(),
            texts: [TextSlot::default(); MAX_TEXTS],
            sizes: [None; MAX_TEXTS],
            texts_len: 0,
            dropped: 0,
            dropped_events: 0,
            truncated_labels: 0,
            dropped_texts: 0,
            scroll_dirty: false,
        }
    }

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
    }

    /// Widgets dropped because the fixed table was full (`MAX_WIDGETS`).
    pub fn dropped_widgets(&self) -> usize {
        self.dropped
    }

    /// Events this table could not deliver since construction or `clear`.
    pub fn dropped_events(&self) -> u32 {
        self.dropped_events
    }

    pub fn truncated_labels(&self) -> u32 {
        self.truncated_labels
    }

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
    pub fn text_size(&self, node: u16) -> Option<f32> {
        self.texts[..self.texts_len]
            .iter()
            .position(|t| t.node == node)
            .and_then(|i| self.sizes[i])
    }
    pub fn texts(&self) -> &[TextSlot] {
        &self.texts[..self.texts_len]
    }
    pub(super) fn push_sized_text(&mut self, node: u16, text: &str, size: Option<f32>) {
        let label = self.authored_label(text);
        if self.texts_len < MAX_TEXTS {
            self.sizes[self.texts_len] = size;
            self.texts[self.texts_len] = TextSlot { node, text: label };
            self.texts_len += 1;
        } else {
            self.dropped_texts = self.dropped_texts.saturating_add(1);
        }
    }

    /// Authored string for a `Text` node, if remembered.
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

    pub fn len(&self) -> usize {
        self.len
    }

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

    pub fn slot(&self, widget: u16) -> Option<&WidgetSlot> {
        self.slots[..self.len].get(widget as usize)
    }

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

    pub fn modal(&self) -> Option<u16> {
        self.modal_stack.top().map(|entry| entry.widget)
    }

    pub fn modal_is_open(&self, widget: u16) -> bool {
        self.modal_stack.contains(widget)
    }

    /// Top modal stack entry (widget + subtree node range), if any.
    pub fn modal_entry(&self) -> Option<ModalEntry> {
        self.modal_stack.top()
    }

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
                slot.button.pressed = rect.contains(point);
                true
            }
            (WidgetKind::Button, TouchPhase::Up) => {
                let clicked = slot.button.pressed && rect.contains(point) && !slot.button.disabled;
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
                slot.button.pressed = rect.contains(point);
                true
            }
            (WidgetKind::Toggle, TouchPhase::Cancel) => {
                slot.button.pressed = false;
                true
            }
            (WidgetKind::Toggle, TouchPhase::Up) => {
                let pressed = std::mem::take(&mut slot.button.pressed);
                if pressed && rect.contains(point) {
                    slot.toggle.on = !slot.toggle.on;
                    sink.push(WidgetEvent::ToggleChanged {
                        widget,
                        on: slot.toggle.on,
                    });
                }
                true
            }
            (WidgetKind::Slider, TouchPhase::Down | TouchPhase::Move) => {
                let value = slot.slider.value_at(rect, point[0]);
                if (value - slot.slider.value).abs() > f32::EPSILON {
                    slot.slider.value = value;
                    sink.push(WidgetEvent::SliderChanged { widget, value });
                }
                self.drag = Some(widget);
                true
            }
            (WidgetKind::Slider, TouchPhase::Up | TouchPhase::Cancel) => {
                self.drag = None;
                true
            }
            (WidgetKind::ScrollContainer, TouchPhase::Down) => {
                slot.scroll.dragging = true;
                slot.scroll.last_y = point[1];
                slot.scroll.last_us = timestamp_us;
                slot.scroll.velocity = 0.0;
                self.drag = Some(widget);
                true
            }
            (WidgetKind::ScrollContainer, TouchPhase::Move) => {
                if !slot.scroll.dragging {
                    return false;
                }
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
            if slot.kind != WidgetKind::ScrollContainer || slot.scroll.dragging {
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
