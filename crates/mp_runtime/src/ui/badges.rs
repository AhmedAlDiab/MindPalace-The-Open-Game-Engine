//! Scene-owned decorations. Their node, widget and name tables are suffixes;
//! the authored flex root and its input walk never include them.

use mp_platform::SafeAreaInsets;
use mp_ui::UIRect;

use super::{LabelBuf, MAX_LABEL_BYTES, MAX_WIDGET_NAME_BYTES, NameBuf, UiTree, WidgetKind};
use crate::GameApp;

pub(crate) struct Badge {
    handle: u64,
    name: NameBuf,
    label: LabelBuf,
    hidden: bool,
    disabled: bool,
}

pub(super) struct LiveBadge {
    handle: u64,
    node: u16,
    pub(super) hidden: bool,
}

impl Badge {
    /// Return the last committed logical visibility of this live badge.
    pub(crate) fn is_visible(&self) -> bool {
        !self.hidden
    }

    /// Borrow the live badge name.
    pub(crate) fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Borrow the live badge label.
    pub(crate) fn label(&self) -> &str {
        self.label.as_str()
    }
}

impl GameApp {
    /// Add an input-transparent badge, including in scenes with no UI document.
    /// Structural edits are cold; the handle cursor belongs to the app, not
    /// the paused scene, and never wraps or overlaps a raw widget/node ID.
    pub fn ui_create_badge(&mut self, name: &str, label: &str) -> Option<u64> {
        let handle = self.next_badge_handle;
        if name.is_empty()
            || name.len() > MAX_WIDGET_NAME_BYTES
            || label.len() > MAX_LABEL_BYTES
            || handle > Self::MAX_EXACT_SCRIPT_ID
            || self.ui_badges.iter().any(|b| b.name.as_str() == name)
            || !self.can_add_badge(name)
        {
            return None;
        }
        let mut key = NameBuf::default();
        key.set(name);
        let mut text = LabelBuf::default();
        text.set(label);
        // A queued write to a missing name predates this incarnation.
        self.ui_mutations.forget(name);
        self.ui_badges.push(Badge {
            handle,
            name: key,
            label: text,
            hidden: false,
            disabled: false,
        });
        self.next_badge_handle += 1;
        Some(handle)
    }

    fn can_add_badge(&self, name: &str) -> bool {
        let count = self.ui_badges.len() + 1;
        let Some(doc) = self.scene().ui.as_ref() else {
            return count <= super::MAX_WIDGETS.min(super::set::MAX_NAMED_NODES);
        };
        // Use the real builder for grid row expansion and the independent
        // widget/name budgets. A full Text table does not consume widget IDs.
        let mut widgets = super::WidgetSet::new();
        let root = super::build::build(&doc.root, &mut 0, &mut widgets);
        widgets.fits_badges(count)
            && widgets.node_for_name(name).is_none()
            && root.node_count() + count <= usize::from(u16::MAX)
    }

    /// Remove only a live badge in the active scene. Never interpret a handle
    /// as a positional widget or node index.
    pub fn ui_remove(&mut self, handle: u64) -> bool {
        let Some(i) = self.ui_badges.iter().position(|b| b.handle == handle) else {
            return false;
        };
        let removed = self.ui_badges.remove(i);
        self.ui_mutations.forget(removed.name.as_str());
        true
    }
}

impl UiTree {
    pub(super) fn badge_index(&self, node: u16) -> Option<usize> {
        let first = self.badges.first()?.node;
        let i = usize::from(node.checked_sub(first)?);
        (i < self.badges.len()).then_some(i)
    }

    pub(super) fn badge_nodes(&self) -> impl Iterator<Item = u16> + '_ {
        self.badges.iter().filter(|b| !b.hidden).map(|b| b.node)
    }

    /// Both lists are in issuance order. Survivors keep their actual live
    /// slots, even if another badge is deleted and recreated under its name.
    pub(super) fn sync_badges(&mut self, desired: &[Badge]) -> bool {
        let mut i = 0;
        let mut changed = false;
        while i < self.badges.len() {
            if desired
                .get(i)
                .is_some_and(|b| b.handle == self.badges[i].handle)
            {
                i += 1;
                continue;
            }
            let from_end = self.badges.len() - i;
            let removed = self.badges.remove(i).node;
            self.widgets_mut().remove_badge(from_end);
            for live in &mut self.badges[i..] {
                live.node -= 1;
            }
            self.pins.remove(removed);
            for pin in self.pins.entries_mut().iter_mut().flatten() {
                if pin.node > removed {
                    pin.node -= 1;
                }
            }
            changed = true;
        }
        if i < desired.len() {
            let base = self.root().node_count();
            for badge in &desired[i..] {
                let Ok(node) = u16::try_from(base + self.badges.len()) else {
                    break;
                };
                let widgets = self.widgets_mut();
                if !widgets.fits_badges(1) || widgets.node_for_name(badge.name.as_str()).is_some() {
                    break;
                }
                let Some(id) = widgets.push(WidgetKind::Badge, node) else {
                    break;
                };
                widgets.register_name(badge.name.as_str(), node);
                if let Some(slot) = widgets.slot_mut(id) {
                    slot.label = badge.label;
                    slot.disabled = badge.disabled;
                }
                self.badges.push(LiveBadge {
                    handle: badge.handle,
                    node,
                    hidden: badge.hidden,
                });
            }
            changed = true;
        }
        changed
    }

    /// Keep consumed badge state available to snapshots and paused scenes.
    pub(super) fn save_badges(&self, desired: &mut [Badge]) {
        for (live, badge) in self.badges.iter().zip(desired) {
            if let Some(id) = self.widgets().widget_for_node(live.node)
                && let Some(slot) = self.widgets().slot(id)
            {
                badge.label = slot.label;
                badge.hidden = live.hidden;
                badge.disabled = slot.disabled;
            }
        }
    }

    /// Append a safe-area-aligned column after the cached authored layout.
    /// No flex invalidation or hit-map entries, even for a leaf/modal root.
    pub(super) fn layout_badges(&mut self, viewport: [f32; 2], insets: SafeAreaInsets) {
        if self.badges.is_empty() {
            return;
        }
        let right = viewport[0] - insets.right as f32;
        let width = (right - insets.left as f32).clamp(0.0, 192.0);
        let mut y = insets.top as f32;
        let available = (viewport[1] - insets.bottom as f32 - y).max(0.0);
        let step = (available / self.badge_nodes().count().max(1) as f32).min(36.0);
        for badge in &self.badges {
            if badge.hidden {
                self.layout.rects.push(UIRect::default());
            } else {
                self.layout.rects.push(UIRect {
                    x: right - width,
                    y,
                    width,
                    height: step.min(32.0),
                });
                y += step;
            }
        }
    }
}

#[cfg(test)]
#[test]
fn last_exact_badge_handle_exhausts_without_wrapping_or_purging_writes() {
    let scene =
        serde_json::from_str(r#"{"name":"limit","canvas":{"width":200,"height":400}}"#).unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    app.next_badge_handle = GameApp::MAX_EXACT_SCRIPT_ID;
    assert_eq!(app.ui_create_badge("", "invalid"), None);
    let last = app.ui_create_badge("last", "ok").unwrap();
    assert_eq!(last, GameApp::MAX_EXACT_SCRIPT_ID);
    assert_eq!(last as f64 as u64, last);
    assert!(app.ui_remove(last));
    assert!(app.ui_set_label("last", "pending"));
    assert_eq!(app.ui_create_badge("last", "too late"), None);
    assert_eq!(app.ui_mutations().len(), 1);
    assert!(!app.ui_remove(last));
    assert!(app.ui_badges.is_empty());
}
