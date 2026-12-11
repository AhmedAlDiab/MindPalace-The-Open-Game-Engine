//! Widget table: fixed-capacity slots, drag routing and inertia.

use mp_ui::UIRect;

use super::overlays::{ModalEntry, ModalStack};
use super::widgets::{
    ButtonState, ImageState, LabelBuf, MAX_TEXTS, ScrollState, SliderState, TextSlot, ToggleState,
    WidgetEvent, WidgetEventSink, WidgetKind,
};
use crate::TouchPhase;

pub use super::widgets::MAX_WIDGETS;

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
    fn new(kind: WidgetKind, node: u16) -> Self {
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

/// Fixed-capacity widget table.
#[derive(Clone, Debug)]
pub struct WidgetSet {
    slots: [WidgetSlot; MAX_WIDGETS],
    len: usize,
    drag: Option<u16>,
    modal_stack: ModalStack,
    texts: [TextSlot; MAX_TEXTS],
    texts_len: usize,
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
            texts_len: 0,
            scroll_dirty: false,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.drag = None;
        self.modal_stack.clear();
        self.texts_len = 0;
        self.scroll_dirty = false;
    }

    /// Remember a `Text` node's string for rendering. Build-time only.
    pub fn push_text(&mut self, node: u16, text: &str) {
        if self.texts_len < MAX_TEXTS {
            let mut label = LabelBuf::default();
            label.set(text);
            self.texts[self.texts_len] = TextSlot { node, text: label };
            self.texts_len += 1;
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
    pub fn push(&mut self, kind: WidgetKind, node: u16) -> Option<u16> {
        if self.len >= MAX_WIDGETS {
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
        let start = self.slot(widget).map_or(0, |slot| slot.node);
        self.modal_stack.push(widget, start, start);
    }

    pub fn modal(&self) -> Option<u16> {
        self.modal_stack.top().map(|entry| entry.widget)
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
        sink.push(WidgetEvent::ModalDismissed {
            widget: entry.widget,
        });
        true
    }

    /// Route one touch sample. `rect` is the widget's laid-out rectangle.
    pub fn touch(
        &mut self,
        widget: u16,
        point: [f32; 2],
        rect: UIRect,
        phase: TouchPhase,
        sink: &mut WidgetEventSink,
    ) -> bool {
        let Some(slot) = self.slot_mut(widget) else {
            return false;
        };
        let mut scroll_moved = false;
        let handled = match (slot.kind, phase) {
            (WidgetKind::Button, TouchPhase::Down) => {
                slot.button.pressed = true;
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
            (WidgetKind::Toggle, TouchPhase::Up) => {
                if rect.contains(point) {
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
                    if phase == TouchPhase::Move {
                        sink.push(WidgetEvent::SliderChanged { widget, value });
                    }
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
                slot.scroll.velocity = 0.0;
                self.drag = Some(widget);
                true
            }
            (WidgetKind::ScrollContainer, TouchPhase::Move) => {
                let delta = slot.scroll.last_y - point[1];
                slot.scroll.last_y = point[1];
                let offset = (slot.scroll.offset + delta).clamp(0.0, slot.scroll.max_offset);
                slot.scroll.velocity = delta;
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
            let next =
                (slot.scroll.offset + slot.scroll.velocity * dt).clamp(0.0, slot.scroll.max_offset);
            if (next - slot.scroll.offset).abs() > f32::EPSILON {
                slot.scroll.offset = next;
                moved = true;
            }
            slot.scroll.velocity *= 0.92;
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
