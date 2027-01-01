//! A successful write reserves or replaces a queue entry. Target names and
//! widget kinds are resolved only when a tree applies the queue.

use crate::GameApp;

use super::widgets::{LabelBuf, MAX_WIDGET_NAME_BYTES, MAX_WIDGETS, NameBuf};

/// A value written to a named widget or node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiValue {
    /// Label variant.
    Label(LabelBuf),
    /// Toggle variant.
    Toggle(bool),
    /// Slider variant.
    Slider(f32),
    /// Scroll offset variant.
    ScrollOffset(f32),
    /// Modal open variant.
    ModalOpen(bool),
    /// Visible variant.
    Visible(bool),
    /// Disabled variant.
    Disabled(bool),
    /// Color variant.
    Color([f32; 4]),
}

impl UiValue {
    pub(super) fn kind_label(&self) -> &'static str {
        match self {
            Self::Label(_) => "ui_label",
            Self::Toggle(_) => "ui_toggle",
            Self::Slider(_) => "ui_slider",
            Self::ScrollOffset(_) => "ui_scroll_offset",
            Self::ModalOpen(_) => "ui_modal",
            Self::Visible(_) => "ui_visible",
            Self::Disabled(_) => "ui_disabled",
            Self::Color(_) => "ui_color",
        }
    }
}

impl Default for UiValue {
    fn default() -> Self {
        Self::Toggle(false)
    }
}

/// One queued mutation: a target name and the value to write.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiMutation {
    /// Name.
    pub name: NameBuf,
    /// Value.
    pub value: UiValue,
}

/// Fixed-capacity table of pending mutations, keeping the last value per
/// target name and value kind.
#[derive(Clone, Debug)]
pub struct UiMutations {
    entries: Box<[UiMutation]>,
    len: usize,
    dropped: u32,
    revision: u64,
}

impl Default for UiMutations {
    fn default() -> Self {
        Self::new()
    }
}

impl UiMutations {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            entries: vec![UiMutation::default(); MAX_WIDGETS].into_boxed_slice(),
            len: 0,
            dropped: 0,
            revision: 0,
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.len = 0;
        self.dropped = 0;
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    pub(super) fn forget(&mut self, name: &str) {
        let mut kept = 0;
        for i in 0..self.len {
            if self.entries[i].name.as_str() != name {
                self.entries[kept] = self.entries[i];
                kept += 1;
            }
        }
        self.len = kept;
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Dropped.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Entries.
    pub fn entries(&self) -> &[UiMutation] {
        &self.entries[..self.len]
    }

    fn record(&mut self, name: &str, value: UiValue) -> bool {
        if name.is_empty() || name.len() > MAX_WIDGET_NAME_BYTES {
            return false;
        }
        let kind = std::mem::discriminant(&value);
        if let Some(existing) = self.entries[..self.len].iter_mut().find(|entry| {
            entry.name.as_str() == name && std::mem::discriminant(&entry.value) == kind
        }) {
            existing.value = value;
            self.revision = self.revision.wrapping_add(1);
            return true;
        }
        if self.len >= MAX_WIDGETS {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        let mut target = NameBuf::default();
        target.set(name);
        self.entries[self.len] = UiMutation {
            name: target,
            value,
        };
        self.len += 1;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Queue a widget label or Text string; rejects values exceeding `MAX_LABEL_BYTES`.
    pub fn set_label(&mut self, name: &str, text: &str) -> bool {
        if text.len() > super::widgets::MAX_LABEL_BYTES {
            return false;
        }
        let mut label = LabelBuf::default();
        label.set(text);
        self.record(name, UiValue::Label(label))
    }

    /// Set toggle.
    pub fn set_toggle(&mut self, name: &str, on: bool) -> bool {
        self.record(name, UiValue::Toggle(on))
    }

    /// Set slider.
    pub fn set_slider(&mut self, name: &str, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        self.record(name, UiValue::Slider(value))
    }

    /// Set scroll offset.
    pub fn set_scroll_offset(&mut self, name: &str, offset: f32) -> bool {
        if !offset.is_finite() {
            return false;
        }
        self.record(name, UiValue::ScrollOffset(offset))
    }

    /// Set modal open.
    pub fn set_modal_open(&mut self, name: &str, open: bool) -> bool {
        self.record(name, UiValue::ModalOpen(open))
    }

    /// Set visible.
    pub fn set_visible(&mut self, name: &str, visible: bool) -> bool {
        self.record(name, UiValue::Visible(visible))
    }

    /// Set disabled.
    pub fn set_disabled(&mut self, name: &str, disabled: bool) -> bool {
        self.record(name, UiValue::Disabled(disabled))
    }

    /// Note dropped.
    pub fn note_dropped(&mut self) {
        self.dropped = self.dropped.saturating_add(1);
    }

    /// Queue a unit RGBA tint. Only Image widgets can apply it.
    pub fn set_color(&mut self, name: &str, rgba: [f32; 4]) -> bool {
        valid_color(rgba) && self.record(name, UiValue::Color(rgba))
    }
}

pub(super) fn valid_color(rgba: [f32; 4]) -> bool {
    rgba.iter().all(|channel| (0.0..=1.0).contains(channel))
}

impl GameApp {
    /// UI mutations.
    pub fn ui_mutations(&self) -> &UiMutations {
        &self.ui_mutations
    }

    /// UI mutations mut.
    pub fn ui_mutations_mut(&mut self) -> &mut UiMutations {
        &mut self.ui_mutations
    }

    /// Queue a label, rejecting and counting strings over the UTF-8 byte limit.
    pub fn ui_set_label(&mut self, name: &str, text: &str) -> bool {
        if text.len() > super::widgets::MAX_LABEL_BYTES {
            self.dropped_labels = self.dropped_labels.saturating_add(1);
            return false;
        }
        self.ui_mutations.set_label(name, text)
    }

    /// Number of oversized label writes rejected since the last reset or scene change.
    pub fn dropped_labels(&self) -> u32 {
        self.dropped_labels
    }

    /// Reset the oversized-label counter without changing queued writes.
    pub fn reset_dropped_labels(&mut self) {
        self.dropped_labels = 0;
    }

    /// UI set toggle.
    pub fn ui_set_toggle(&mut self, name: &str, on: bool) -> bool {
        self.ui_mutations.set_toggle(name, on)
    }

    /// UI set slider.
    pub fn ui_set_slider(&mut self, name: &str, value: f32) -> bool {
        self.ui_mutations.set_slider(name, value)
    }

    /// UI set scroll offset.
    pub fn ui_set_scroll_offset(&mut self, name: &str, offset: f32) -> bool {
        self.ui_mutations.set_scroll_offset(name, offset)
    }

    /// UI set modal open.
    pub fn ui_set_modal_open(&mut self, name: &str, open: bool) -> bool {
        self.ui_mutations.set_modal_open(name, open)
    }

    /// UI set visible.
    pub fn ui_set_visible(&mut self, name: &str, visible: bool) -> bool {
        self.ui_mutations.set_visible(name, visible)
    }

    /// UI set disabled.
    pub fn ui_set_disabled(&mut self, name: &str, disabled: bool) -> bool {
        self.ui_mutations.set_disabled(name, disabled)
    }

    /// UI set color.
    pub fn ui_set_color(&mut self, name: &str, rgba: [f32; 4]) -> bool {
        self.ui_mutations.set_color(name, rgba)
    }
}
