//! The runtime HUD tree: layout, hit testing and widget routing.

use mp_platform::SafeAreaInsets;
use mp_schema::UiDoc;
use mp_ui::{LayoutEngine, UILayout, UINode, UIRect};

use super::build::build;
use super::hit::{CanvasClip, HitMap, HitTarget};
use super::overlays::{Spotlight, ToastQueue};
use super::pins::{PinTable, pin_override};
use super::set::WidgetSet;
use super::widgets::{MAX_WIDGETS, WidgetEventSink, WidgetKind};
use crate::TouchEvent;

#[path = "capture.rs"]
mod capture;
#[path = "mutate.rs"]
mod mutate;

/// Root node plus cached layout, widgets and hit targets.
pub struct UiTree {
    pub(super) scene_revision: Option<u64>,
    pub(super) asset_revision: Option<u64>,
    pub(super) image_auto_size: Box<[[bool; 2]]>,
    pub(super) applied_revision: Option<u64>,
    pub(super) badges: Vec<super::badges::LiveBadge>,
    engine: LayoutEngine,
    root: UINode,
    pub(super) layout: UILayout,
    widgets: WidgetSet,
    hit: HitMap,
    toasts: ToastQueue,
    spotlight: Spotlight,
    pub(super) overlay: crate::overlay::OverlayState,
    captures: [Option<capture::Capture>; 10],
    scroll_clips: Box<[Option<UIRect>]>,
    pub(super) pins: PinTable,
}

impl UiTree {
    /// Build a tree around `root` with no widgets.
    pub fn new(root: UINode) -> Self {
        let nodes = root.node_count();
        Self {
            scene_revision: None,
            asset_revision: None,
            image_auto_size: vec![[false; 2]; MAX_WIDGETS].into_boxed_slice(),
            applied_revision: None,
            badges: Vec::new(),
            engine: LayoutEngine::with_capacity(nodes),
            root,
            layout: UILayout::default(),
            widgets: WidgetSet::new(),
            hit: HitMap::new(),
            toasts: ToastQueue::new(),
            spotlight: Spotlight::new(),
            overlay: crate::overlay::OverlayState::new(),
            captures: [None; 10],
            scroll_clips: vec![None; MAX_WIDGETS].into_boxed_slice(),
            pins: PinTable::new(),
        }
    }

    /// Create an empty tree; call [`UiTree::set_root`] before layout.
    pub fn empty() -> Self {
        Self {
            scene_revision: None,
            asset_revision: None,
            image_auto_size: vec![[false; 2]; MAX_WIDGETS].into_boxed_slice(),
            applied_revision: None,
            badges: Vec::new(),
            engine: LayoutEngine::new(),
            root: UINode::default(),
            layout: UILayout::default(),
            widgets: WidgetSet::new(),
            hit: HitMap::new(),
            toasts: ToastQueue::new(),
            spotlight: Spotlight::new(),
            overlay: crate::overlay::OverlayState::new(),
            captures: [None; 10],
            scroll_clips: vec![None; MAX_WIDGETS].into_boxed_slice(),
            pins: PinTable::new(),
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
        self.scene_revision = None;
        self.asset_revision = None;
        self.applied_revision = None;
        self.badges.clear();
        self.overlay.clear();
        self.root = root;
        self.widgets.clear();
        self.hit.clear();
        self.captures.fill(None);
        self.scroll_clips.fill(None);
        self.pins.clear();
        self.mark_dirty();
    }

    /// Root.
    pub fn root(&self) -> &UINode {
        &self.root
    }

    /// Root mut.
    pub fn root_mut(&mut self) -> &mut UINode {
        self.mark_dirty();
        &mut self.root
    }

    /// Layout.
    pub fn layout(&self) -> &UILayout {
        &self.layout
    }

    /// Widgets.
    pub fn widgets(&self) -> &WidgetSet {
        &self.widgets
    }

    /// Widgets mut.
    pub fn widgets_mut(&mut self) -> &mut WidgetSet {
        &mut self.widgets
    }

    /// Hit map.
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
        self.layout_badges(viewport, insets);
        self.rebuild_hit();
    }

    /// Rebuild hit targets from the current layout. Widgets inside a
    /// `ScrollContainer` get offset-applied rects and the container rect as
    /// their clip — the same transform the renderer applies — so drags and
    /// inertia stay touch-accurate without a viewport resize.
    pub fn rebuild_hit(&mut self) {
        self.hit.clear();
        self.scroll_clips.fill(None);
        let mut index = 0usize;
        walk_hit(
            &self.root,
            &self.layout,
            &mut self.widgets,
            &mut self.hit,
            &mut index,
            None,
            0,
            &self.pins,
            [0.0; 2],
            &mut self.scroll_clips,
        );
        // A modal owns the touch surface: everything below its layer is
        // unreachable, so backdrop taps are reported as handled by
        // `apply_touch` instead of clicking a button behind the scrim.
        if self.active_modal_entry().is_some() {
            self.hit.retain_layer(1);
        }
    }

    /// Route one touch sample. Returns `true` when a widget consumed it.
    ///
    /// Spotlight first (outside the target is eaten, inside passes through),
    /// then modal stack (only the top modal's subtree is hittable; anything
    /// else is eaten so the scene behind cannot react).
    pub fn apply_touch(&mut self, event: TouchEvent, sink: &mut WidgetEventSink) -> bool {
        let handled = self.route_touch(event, sink);
        if self.widgets.take_scroll_dirty() {
            self.rebuild_hit();
        }
        handled
    }

    /// Close the open modal. Returns `true` when the back press was consumed.
    pub fn handle_back(&mut self, sink: &mut WidgetEventSink) -> bool {
        let dismissed = self.widgets.dismiss_modal(sink);
        if dismissed {
            self.rebuild_hit();
        }
        dismissed
    }

    /// Top open modal entry when it is also visible (not hidden via `set_visible`).
    pub(super) fn active_modal_entry(&self) -> Option<super::overlays::ModalEntry> {
        self.widgets
            .modal_entry()
            .filter(|entry| !self.node_hidden(entry.node_start))
    }

    /// True while a visible modal covers the scene.
    pub fn has_open_modal(&self) -> bool {
        self.active_modal_entry().is_some()
    }

    /// Advance scroll inertia. Applies the same dirty-rebuild as touches.
    pub fn step_scroll(&mut self, dt: f32) {
        self.widgets.step_scroll(dt);
        if self.widgets.take_scroll_dirty() {
            self.rebuild_hit();
        }
    }

    /// One frame of overlay time: scroll inertia + toast expiry.
    pub fn step(&mut self, dt: f32) {
        self.step_scroll(dt);
        self.toasts.update(dt);
    }

    /// Toasts.
    pub fn toasts(&self) -> &ToastQueue {
        &self.toasts
    }

    /// Toasts mut.
    pub fn toasts_mut(&mut self) -> &mut ToastQueue {
        &mut self.toasts
    }

    /// Currently active runtime overlay or banner text, if any.
    pub fn overlay_text(&self) -> Option<&str> {
        self.overlay.text()
    }

    /// Spotlight.
    pub fn spotlight(&self) -> &Spotlight {
        &self.spotlight
    }

    /// Spotlight mut.
    pub fn spotlight_mut(&mut self) -> &mut Spotlight {
        &mut self.spotlight
    }

    /// Current scroll offset of a widget, found by its node index.
    pub fn scroll_offset_of_node(&self, node: u16) -> f32 {
        self.widgets
            .widget_for_node(node)
            .map(|widget| self.widgets.scroll_offset(widget))
            .unwrap_or(0.0)
    }

    /// Resolved clipping rectangle for a scroll container after ancestor
    /// offsets and intersections have been applied.
    pub fn scroll_clip(&self, widget: u16) -> Option<UIRect> {
        self.scroll_clips
            .get(usize::from(widget))
            .copied()
            .flatten()
    }
}

impl Default for UiTree {
    fn default() -> Self {
        Self::empty()
    }
}

/// Pre-order walk building hit targets with scroll offsets/clips applied.
/// `scroll` carries the enclosing container's (effective rect, offset) and
/// `layer` the inherited modal layer: a modal subtree stays on layer 1 so its
/// own children outrank the container that was pushed first.
#[allow(clippy::too_many_arguments)]
fn walk_hit(
    node: &UINode,
    layout: &UILayout,
    widgets: &mut WidgetSet,
    hit: &mut HitMap,
    index: &mut usize,
    scroll: Option<(UIRect, f32)>,
    layer: u8,
    pins: &PinTable,
    pin: [f32; 2],
    scroll_clips: &mut [Option<UIRect>],
) {
    let node_index = *index;
    *index += 1;
    if node.hidden {
        *index += node.node_count().saturating_sub(1);
        return;
    }
    if u16::try_from(node_index)
        .ok()
        .is_some_and(|id| pins.get(id).is_some_and(|entry| entry.hidden))
    {
        *index += node.node_count().saturating_sub(1);
        return;
    }
    // The widget set addresses nodes with `u16`. A tree past 65,535 nodes cannot
    // be addressed, so stop registering hit targets instead of wrapping the cast
    // and aliasing an unrelated node. The walk keeps counting indices so the
    // following siblings still line up with `UILayout`.
    let Some(node_id) = u16::try_from(node_index).ok() else {
        log::warn!(
            "ui tree has more than {} nodes; hit-testing is truncated at index {node_index}",
            u16::MAX
        );
        for child in &node.children {
            walk_hit(
                child,
                layout,
                widgets,
                hit,
                index,
                scroll,
                layer,
                pins,
                pin,
                scroll_clips,
            );
        }
        return;
    };
    let raw = layout.get(node_index).unwrap_or_default();
    let widget = widgets.widget_for_node(node_id);
    let kind = widget.and_then(|w| widgets.slot(w)).map(|slot| slot.kind);
    let inherited = if kind == Some(WidgetKind::Modal) {
        [0.0, 0.0]
    } else {
        pin
    };
    let total = pin_override(pins, node_id, raw).unwrap_or(inherited);
    let base = UIRect {
        x: raw.x + total[0],
        y: raw.y + total[1],
        ..raw
    };
    let rect = match scroll {
        Some((_, offset)) => UIRect {
            y: base.y - offset,
            ..base
        },
        None => base,
    };
    if kind == Some(WidgetKind::Modal) && widget.is_some_and(|id| !widgets.modal_is_open(id)) {
        *index += node.node_count() - 1;
        return;
    }
    let (scroll, rect) = if kind == Some(WidgetKind::Modal) {
        (None, base)
    } else {
        (scroll, rect)
    };
    let layer = if kind == Some(WidgetKind::Modal) {
        1
    } else {
        layer
    };
    let mut child_scroll = scroll;
    // Panels and modals are layout containers, not hit targets. Modal backdrop
    // touches are consumed from the modal stack so the full-canvas modal node
    // never masks its centered children or leaks into backdrop hit lookups.
    if let Some(widget) = widget
        && !matches!(kind, Some(WidgetKind::Panel | WidgetKind::Modal))
    {
        let slot = widgets.slot(widget);
        hit.push(HitTarget {
            widget,
            node: node_id,
            rect,
            clip: scroll.map(|(container, _)| CanvasClip(container)),
            layer,
        });
        if kind == Some(WidgetKind::ScrollContainer) {
            let offset = slot.map_or(0.0, |slot| slot.scroll.offset);
            let clip = scroll.map_or(rect, |(parent, _)| intersect(rect, parent));
            if let Some(resolved) = scroll_clips.get_mut(usize::from(widget)) {
                *resolved = Some(clip);
            }
            child_scroll = Some((clip, scroll.map_or(0.0, |(_, prev)| prev) + offset));
        }
    }
    for child in &node.children {
        walk_hit(
            child,
            layout,
            widgets,
            hit,
            index,
            child_scroll,
            layer,
            pins,
            total,
            scroll_clips,
        );
    }
    if kind == Some(WidgetKind::Modal) {
        // Subtree range complete: record the exclusive end on the stack top.
        // The end can legitimately be one past the last addressable node, so it
        // saturates instead of wrapping.
        let end = u16::try_from(*index).unwrap_or(u16::MAX);
        if let Some(widget) = widget {
            widgets.modal_stack_mut().set_end(widget, end);
        }
    }
}

fn intersect(rect: UIRect, parent: UIRect) -> UIRect {
    let x = rect.x.max(parent.x);
    let y = rect.y.max(parent.y);
    UIRect {
        x,
        y,
        width: ((rect.x + rect.width).min(parent.x + parent.width) - x).max(0.0),
        height: ((rect.y + rect.height).min(parent.y + parent.height) - y).max(0.0),
    }
}

#[cfg(test)]
#[path = "modal_layout_tests.rs"]
mod modal_layout_tests;
#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
