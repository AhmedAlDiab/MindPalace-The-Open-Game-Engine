//! Subtree-aware pin lookup shared by effective rects and diagnostics.

use mp_ui::{UINode, UIRect};

use super::tree::UiTree;
use super::widgets::WidgetKind;

impl UiTree {
    /// Pin hidden flag and absolute offset from the raw layout rect for `node`.
    ///
    /// Mirrors the hit walk and renderer: a pinned node overrides its
    /// ancestor's offset, modal nodes drop inherited offset, and a hidden pin
    /// hides its whole subtree.
    pub fn pin_state(&self, node: u16) -> (bool, [f32; 2]) {
        fn walk(
            tree: &UiTree,
            node: &UINode,
            index: &mut u16,
            target: u16,
            inherited: [f32; 2],
        ) -> Option<(bool, [f32; 2])> {
            let current = *index;
            *index = index.saturating_add(1);
            if tree.pins().get(current).is_some_and(|pin| pin.hidden) {
                let count = u16::try_from(node.node_count()).unwrap_or(u16::MAX);
                let end = current.saturating_add(count);
                if (current..end).contains(&target) {
                    return Some((true, [0.0, 0.0]));
                }
                *index = end;
                return None;
            }
            let widget = tree.widgets().widget_for_node(current);
            let modal = widget
                .and_then(|id| tree.widgets().slot(id))
                .is_some_and(|slot| slot.kind == WidgetKind::Modal);
            let inherited = if modal { [0.0, 0.0] } else { inherited };
            let raw = tree.layout.get(current as usize).unwrap_or_default();
            let total = tree.pin_override(current, raw).unwrap_or(inherited);
            if current == target {
                return Some((false, total));
            }
            for child in &node.children {
                if let Some(found) = walk(tree, child, index, target, total) {
                    return Some(found);
                }
            }
            None
        }
        if self.pins.is_empty() {
            return (false, [0.0, 0.0]);
        }
        if self.badge_index(node).is_some() {
            let raw = self.layout.get(node as usize).unwrap_or_default();
            return (
                self.pin_hidden(node),
                self.pin_override(node, raw).unwrap_or_default(),
            );
        }
        let mut index = 0u16;
        walk(self, self.root(), &mut index, node, [0.0, 0.0]).unwrap_or((false, [0.0, 0.0]))
    }

    /// Raw layout rect shifted to where a pin draws it, or `None` when the
    /// node has no layout rect or a pin hides it.
    pub fn effective_rect(&self, node: u16) -> Option<UIRect> {
        let raw = self.layout.get(node as usize)?;
        let (hidden, total) = self.pin_state(node);
        if hidden {
            return None;
        }
        Some(UIRect {
            x: raw.x + total[0],
            y: raw.y + total[1],
            ..raw
        })
    }

    /// Cumulative scroll offset subtracted from `node`'s layout rect, mirroring
    /// the hit walk's scroll inheritance. Defaults to `0.0` when not found.
    ///
    /// A modal node and its descendants ignore any scroll inherited from
    /// ancestors, matching the hit walk's modal reset and the overlay
    /// renderer that draws modal content from raw layout rects; their offset
    /// stays `0.0` even when the modal is nested inside a scrolled container.
    pub fn scroll_offset_for(&self, node: u16) -> f32 {
        fn walk(
            tree: &UiTree,
            node: &UINode,
            index: &mut u16,
            target: u16,
            inherited: f32,
        ) -> Option<f32> {
            let current = *index;
            *index = index.saturating_add(1);
            if node.hidden || tree.pins().get(current).is_some_and(|pin| pin.hidden) {
                let count = u16::try_from(node.node_count()).unwrap_or(u16::MAX);
                *index = current.saturating_add(count);
                return None;
            }
            let widget = tree.widgets().widget_for_node(current);
            let slot = widget.and_then(|id| tree.widgets().slot(id));
            let kind = slot.map(|slot| slot.kind);
            let offset = if kind == Some(WidgetKind::Modal) {
                0.0
            } else {
                inherited
            };
            if current == target {
                return Some(offset);
            }
            let child_offset = match kind {
                Some(WidgetKind::ScrollContainer) => {
                    offset + slot.map_or(0.0, |slot| slot.scroll.offset)
                }
                _ => offset,
            };
            for child in &node.children {
                if let Some(found) = walk(tree, child, index, target, child_offset) {
                    return Some(found);
                }
            }
            None
        }
        let mut index = 0u16;
        walk(self, self.root(), &mut index, node, 0.0).unwrap_or(0.0)
    }

    /// Pin-offset rect with the node's inherited scroll offset applied, for
    /// diagnostics. Pin-only [`UiTree::effective_rect`] stays unchanged.
    pub fn display_rect(&self, node: u16) -> Option<UIRect> {
        let mut rect = self.effective_rect(node)?;
        rect.y -= self.scroll_offset_for(node);
        Some(rect)
    }
}
