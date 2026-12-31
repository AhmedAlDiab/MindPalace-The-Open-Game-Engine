//! Name-addressed mutation of the runtime UI tree.

use crate::ui::mutations::{UiMutations, UiValue};

use super::*;

impl UiTree {
    /// Widget by name.
    pub fn widget_by_name(&self, name: &str) -> Option<u16> {
        self.widgets.widget_for_name(name)
    }

    /// Node by name.
    pub fn node_by_name(&self, name: &str) -> Option<u16> {
        self.widgets.node_for_name(name)
    }

    /// Set label.
    pub fn set_label(&mut self, name: &str, text: &str) -> bool {
        let Some(widget) = self.widget_by_name(name) else {
            return false;
        };
        self.widgets.set_label(widget, text)
    }

    /// Text nodes are render-only and have no widget ID.
    pub fn set_text(&mut self, name: &str, text: &str) -> bool {
        let Some(node) = self.node_by_name(name) else {
            return false;
        };
        self.widgets.set_text(node, text)
    }

    /// Tint an Image without changing its resolution, frame or size.
    pub fn set_color(&mut self, name: &str, rgba: [f32; 4]) -> bool {
        let Some(widget) = self.widget_by_name(name) else {
            return false;
        };
        let Some(slot) = self.widgets.slot_mut(widget) else {
            return false;
        };
        if slot.kind != WidgetKind::Image || !crate::ui::mutations::valid_color(rgba) {
            return false;
        }
        slot.image.tint = rgba;
        true
    }

    /// Set toggle.
    pub fn set_toggle(&mut self, name: &str, on: bool) -> bool {
        let Some(widget) = self.widget_by_name(name) else {
            return false;
        };
        self.widgets.set_toggle(widget, on)
    }

    /// Set slider.
    pub fn set_slider(&mut self, name: &str, value: f32) -> bool {
        let Some(widget) = self.widget_by_name(name) else {
            return false;
        };
        self.widgets.set_slider(widget, value)
    }

    /// Set scroll offset.
    pub fn set_scroll_offset(&mut self, name: &str, offset: f32) -> bool {
        let Some(widget) = self.widget_by_name(name) else {
            return false;
        };
        let ok = self.widgets.set_scroll_offset(widget, offset);
        if self.widgets.take_scroll_dirty() {
            self.rebuild_hit();
        }
        ok
    }

    /// Set modal open.
    pub fn set_modal_open(&mut self, name: &str, open: bool) -> bool {
        self.set_modal_open_with_exclusive(name, open, false)
    }

    /// Set modal open, optionally closing all other open modals when `exclusive` is `true`.
    pub fn set_modal_open_with_exclusive(
        &mut self,
        name: &str,
        open: bool,
        exclusive: bool,
    ) -> bool {
        let Some(widget) = self.widget_by_name(name) else {
            return false;
        };
        let prev_top = self.widgets.modal();
        let was = self.widgets.modal_is_open(widget);
        let ok = self
            .widgets
            .set_modal_with_exclusive(widget, open, exclusive);
        if ok && (was != self.widgets.modal_is_open(widget) || prev_top != self.widgets.modal()) {
            self.mark_dirty();
            self.rebuild_hit();
        }
        ok
    }

    /// Set disabled.
    pub fn set_disabled(&mut self, name: &str, disabled: bool) -> bool {
        let Some(start) = self.node_by_name(name) else {
            return false;
        };
        let Some(end) = self.subtree_end(start) else {
            return false;
        };
        self.widgets.set_disabled_range(start, end, disabled)
    }

    fn subtree_end(&self, target: u16) -> Option<u16> {
        if self.badge_index(target).is_some() {
            return target.checked_add(1);
        }
        fn walk(node: &UINode, target: u16, index: &mut u16) -> Option<u16> {
            let current = *index;
            *index = index.saturating_add(1);
            if current == target {
                let count = u16::try_from(node.node_count()).unwrap_or(u16::MAX);
                return Some(current.saturating_add(count));
            }
            for child in &node.children {
                if let Some(end) = walk(child, target, index) {
                    return Some(end);
                }
            }
            None
        }
        let mut index = 0u16;
        walk(&self.root, target, &mut index)
    }

    /// Set visible.
    pub fn set_visible(&mut self, name: &str, visible: bool) -> bool {
        let Some(node_id) = self.node_by_name(name) else {
            return false;
        };
        if let Some(i) = self.badge_index(node_id) {
            self.badges[i].hidden = !visible;
            return true;
        }
        let mut root = std::mem::take(&mut self.root);
        let mut index = 0u16;
        let found = find_mut(&mut root, node_id, &mut index);
        let outcome = match found {
            Some(node) if node.hidden != visible => Some(false),
            Some(node) => {
                node.hidden = !visible;
                Some(true)
            }
            None => None,
        };
        self.root = root;
        match outcome {
            Some(changed) => {
                if changed {
                    self.mark_dirty();
                    self.rebuild_hit();
                }
                true
            }
            None => false,
        }
    }

    /// Apply mutations.
    pub fn apply_mutations(&mut self, mutations: &UiMutations) -> usize {
        self.apply_mutations_with(mutations, false, |_, _| {})
    }

    pub(in crate::ui) fn apply_mutations_with<F: FnMut(&str, &str)>(
        &mut self,
        mutations: &UiMutations,
        exclusive_modals: bool,
        mut on_miss: F,
    ) -> usize {
        let mut applied = 0;
        for entry in mutations.entries() {
            let name = entry.name.as_str();
            let ok = match entry.value {
                UiValue::Label(text) => {
                    self.set_label(name, text.as_str()) || self.set_text(name, text.as_str())
                }
                UiValue::Toggle(on) => self.set_toggle(name, on),
                UiValue::Slider(value) => self.set_slider(name, value),
                UiValue::ScrollOffset(offset) => self.set_scroll_offset(name, offset),
                UiValue::ModalOpen(open) => {
                    self.set_modal_open_with_exclusive(name, open, exclusive_modals)
                }
                UiValue::Visible(visible) => self.set_visible(name, visible),
                UiValue::Disabled(disabled) => self.set_disabled(name, disabled),
                UiValue::Color(rgba) => self.set_color(name, rgba),
            };
            if ok {
                applied += 1;
            } else {
                let name_missing = match entry.value {
                    UiValue::Label(_) => {
                        self.widget_by_name(name).is_none() && self.node_by_name(name).is_none()
                    }
                    UiValue::Toggle(_)
                    | UiValue::Slider(_)
                    | UiValue::ScrollOffset(_)
                    | UiValue::ModalOpen(_)
                    | UiValue::Color(_) => self.widget_by_name(name).is_none(),
                    UiValue::Visible(_) | UiValue::Disabled(_) => self.node_by_name(name).is_none(),
                };
                if name_missing {
                    on_miss(entry.value.kind_label(), name);
                }
            }
        }
        applied
    }

    /// Node hidden.
    pub fn node_hidden(&self, node: u16) -> bool {
        if let Some(i) = self.badge_index(node) {
            return self.badges[i].hidden;
        }
        fn walk(node: &UINode, target: u16, index: &mut u16, inherited: bool) -> Option<bool> {
            let current = *index;
            *index = index.saturating_add(1);
            let hidden = inherited || node.hidden;
            if current == target {
                return Some(hidden);
            }
            for child in &node.children {
                if let Some(found) = walk(child, target, index, hidden) {
                    return Some(found);
                }
            }
            None
        }
        let mut index = 0u16;
        walk(&self.root, node, &mut index, false).unwrap_or(false)
    }

    /// Return `true` when any strict ancestor of `target` is a closed modal.
    pub fn inside_closed_modal(&self, target: u16) -> bool {
        fn walk(
            node: &UINode,
            widgets: &WidgetSet,
            target: u16,
            index: &mut u16,
            closed: bool,
        ) -> Option<bool> {
            let current = *index;
            *index = index.saturating_add(1);
            if current == target {
                return Some(closed);
            }
            let next_closed = closed
                || widgets
                    .widget_for_node(current)
                    .and_then(|w| widgets.slot(w).map(|s| (w, s.kind)))
                    .is_some_and(|(w, kind)| {
                        kind == WidgetKind::Modal && !widgets.modal_is_open(w)
                    });
            for child in &node.children {
                if let Some(found) = walk(child, widgets, target, index, next_closed) {
                    return Some(found);
                }
            }
            None
        }
        let mut index = 0u16;
        walk(&self.root, &self.widgets, target, &mut index, false).unwrap_or(false)
    }
}

fn find_mut<'a>(node: &'a mut UINode, target: u16, index: &mut u16) -> Option<&'a mut UINode> {
    let current = *index;
    *index = index.saturating_add(1);
    if current == target {
        return Some(node);
    }
    for child in &mut node.children {
        if let Some(found) = find_mut(child, target, index) {
            return Some(found);
        }
    }
    None
}
