//! The runtime HUD tree: layout, hit testing and widget routing.

use mp_platform::SafeAreaInsets;
use mp_schema::UiDoc;
use mp_ui::{LayoutEngine, UILayout, UINode, UIRect};

use super::build::build;
use super::hit::{HitMap, HitTarget};
use super::set::WidgetSet;
use super::widgets::{WidgetEventSink, WidgetKind};
use crate::TouchEvent;

/// Root node plus cached layout, widgets and hit targets.
pub struct UiTree {
    engine: LayoutEngine,
    root: UINode,
    layout: UILayout,
    widgets: WidgetSet,
    hit: HitMap,
}

impl UiTree {
    /// Build a tree around `root` with no widgets.
    pub fn new(root: UINode) -> Self {
        let nodes = root.node_count();
        Self {
            engine: LayoutEngine::with_capacity(nodes),
            root,
            layout: UILayout::default(),
            widgets: WidgetSet::new(),
            hit: HitMap::new(),
        }
    }

    /// Create an empty tree; call [`UiTree::set_root`] before layout.
    pub fn empty() -> Self {
        Self {
            engine: LayoutEngine::new(),
            root: UINode::default(),
            layout: UILayout::default(),
            widgets: WidgetSet::new(),
            hit: HitMap::new(),
        }
    }

    /// Build a tree and its widgets from an authored screen.
    pub fn from_doc(doc: &UiDoc) -> Self {
        let mut widgets = WidgetSet::new();
        let mut cursor = 0u16;
        let root = build(&doc.root, &mut cursor, &mut widgets);
        let mut tree = Self::new(root);
        tree.widgets = widgets;
        tree
    }

    /// Replace the tree. Widgets and hit targets are dropped because node
    /// indices no longer match.
    pub fn set_root(&mut self, root: UINode) {
        self.root = root;
        self.widgets.clear();
        self.hit.clear();
        self.mark_dirty();
    }

    pub fn root(&self) -> &UINode {
        &self.root
    }

    pub fn root_mut(&mut self) -> &mut UINode {
        self.mark_dirty();
        &mut self.root
    }

    pub fn layout(&self) -> &UILayout {
        &self.layout
    }

    pub fn widgets(&self) -> &WidgetSet {
        &self.widgets
    }

    pub fn widgets_mut(&mut self) -> &mut WidgetSet {
        &mut self.widgets
    }

    pub fn hit_map(&self) -> &HitMap {
        &self.hit
    }

    /// Rectangle of node `index` in pre-order.
    pub fn rect(&self, index: usize) -> Option<UIRect> {
        self.layout.get(index)
    }

    /// Force the next update to recompute, even with unchanged inputs.
    pub fn mark_dirty(&mut self) {
        self.engine.invalidate();
    }

    /// Lay the tree out at `viewport` size, inset by `insets`.
    pub fn update(&mut self, viewport: [f32; 2], insets: SafeAreaInsets) {
        self.engine
            .compute_into(&self.root, viewport, insets, &mut self.layout);
        self.rebuild_hit();
    }

    /// Rebuild hit targets from the current layout.
    pub fn rebuild_hit(&mut self) {
        self.hit.clear();
        for widget in 0..self.widgets.len() as u16 {
            let Some(slot) = self.widgets.slot(widget) else {
                continue;
            };
            let Some(rect) = self.layout.get(slot.node as usize) else {
                continue;
            };
            let layer = u8::from(slot.kind == WidgetKind::Modal);
            self.hit.push(HitTarget {
                widget,
                node: slot.node,
                rect,
                clip: None,
                layer,
            });
        }
    }

    /// Route one touch sample. Returns `true` when a widget consumed it.
    ///
    /// While a modal is open, touches outside it are eaten so the scene behind
    /// cannot react.
    pub fn apply_touch(&mut self, event: TouchEvent, sink: &mut WidgetEventSink) -> bool {
        let point = [event.x, event.y];
        if let Some(modal) = self.widgets.modal() {
            let inside = self
                .widgets
                .slot(modal)
                .and_then(|slot| self.layout.get(slot.node as usize))
                .map(|rect| rect.contains(point))
                .unwrap_or(false);
            if !inside {
                return true;
            }
        }
        let Some(widget) = self.hit.hit(point) else {
            return false;
        };
        let Some(node) = self.widgets.slot(widget).map(|slot| slot.node) else {
            return false;
        };
        let rect = self.layout.get(node as usize).unwrap_or_default();
        self.widgets.touch(widget, point, rect, event.phase, sink)
    }

    /// Close the open modal. Returns `true` when the back press was consumed.
    pub fn handle_back(&mut self, sink: &mut WidgetEventSink) -> bool {
        self.widgets.dismiss_modal(sink)
    }

    /// True while a modal covers the scene.
    pub fn has_open_modal(&self) -> bool {
        self.widgets.modal().is_some()
    }

    /// Advance scroll inertia.
    pub fn step_scroll(&mut self, dt: f32) {
        self.widgets.step_scroll(dt);
    }

    /// Current scroll offset of a widget, found by its node index.
    pub fn scroll_offset_of_node(&self, node: u16) -> f32 {
        self.widgets
            .widget_for_node(node)
            .map(|widget| self.widgets.scroll_offset(widget))
            .unwrap_or(0.0)
    }
}

impl Default for UiTree {
    fn default() -> Self {
        Self::empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TouchPhase, WidgetEvent};
    use mp_ui::UIStyle;

    fn doc(json: &str) -> UiDoc {
        serde_json::from_str(json).unwrap()
    }

    fn touch(x: f32, y: f32, phase: TouchPhase) -> TouchEvent {
        TouchEvent {
            pointer_id: 0,
            x,
            y,
            phase,
        }
    }

    #[test]
    fn update_fills_the_cached_layout() {
        let mut tree = UiTree::new(UINode::with_children(
            UIStyle::row().with_padding([10.0, 20.0, 10.0, 20.0]),
            vec![UINode::leaf(30.0, 30.0)],
        ));
        tree.update([200.0, 100.0], SafeAreaInsets::ZERO);
        assert_eq!(tree.layout().len(), 2);
        assert_eq!(tree.rect(1).map(|rect| rect.x), Some(10.0));
    }

    #[test]
    fn set_root_changes_the_result() {
        let mut tree = UiTree::empty();
        tree.set_root(UINode::leaf(20.0, 20.0));
        tree.update([50.0, 50.0], SafeAreaInsets::ZERO);
        assert_eq!(tree.layout().len(), 1);
        tree.set_root(UINode::with_children(
            UIStyle::column(),
            vec![UINode::leaf(10.0, 10.0)],
        ));
        tree.update([50.0, 50.0], SafeAreaInsets::ZERO);
        assert_eq!(tree.layout().len(), 2);
    }

    #[test]
    fn a_button_tap_emits_one_click() {
        let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","width":200,"height":200,
                "children":[{"type":"button","label":"Play","width":100,"height":100}]}}"#));
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
        assert_eq!(tree.widgets().len(), 1);
        let mut sink = WidgetEventSink::new();
        assert!(tree.apply_touch(touch(50.0, 50.0, TouchPhase::Down), &mut sink));
        assert!(tree.apply_touch(touch(50.0, 50.0, TouchPhase::Up), &mut sink));
        assert!(matches!(sink.get(0), Some(WidgetEvent::Click { .. })));
    }

    #[test]
    fn taps_outside_widgets_are_not_consumed() {
        let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","width":200,"height":200,
                "children":[{"type":"button","label":"Play","width":100,"height":100}]}}"#));
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
        let mut sink = WidgetEventSink::new();
        assert!(!tree.apply_touch(touch(150.0, 150.0, TouchPhase::Down), &mut sink));
    }

    #[test]
    fn modal_blocks_the_scene_and_back_closes_it() {
        let mut tree = UiTree::from_doc(&doc(r#"{"root":{"type":"stack","children":[
                {"type":"button","label":"Play","width":200,"height":100},
                {"type":"modal","open":true,"children":[
                    {"type":"button","label":"Close","width":400,"height":400}
                ]}
            ]}}"#));
        tree.update([400.0, 400.0], SafeAreaInsets::ZERO);
        assert!(tree.has_open_modal());
        let mut sink = WidgetEventSink::new();
        assert!(tree.apply_touch(touch(10.0, 10.0, TouchPhase::Down), &mut sink));
        assert!(sink.is_empty());
        assert!(tree.handle_back(&mut sink));
        assert!(!tree.has_open_modal());
        assert!(matches!(
            sink.get(0),
            Some(WidgetEvent::ModalDismissed { .. })
        ));
        assert!(!tree.handle_back(&mut sink));
    }
}
