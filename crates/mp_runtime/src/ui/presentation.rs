//! Shared host reconciliation and read-only snapshot construction.

use super::{UiTree, image::resolve_images};
use crate::GameApp;

impl GameApp {
    /// Return logical visibility from the last committed presentation, not pending writes.
    /// Before the first presentation this reflects authored state. Missing or empty
    /// names are false; hidden ancestors and closed modals hide their descendants.
    /// Disabled state, alpha, viewport bounds, and hit-test eligibility are ignored.
    /// Only `present_ui` or `present_headless_ui`, not `sync_ui` or read-only
    /// snapshots, commits queued visibility and modal changes.
    pub fn ui_is_visible(&self, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        self.ui_visibility
            .iter()
            .find(|(key, _)| key.as_str() == name)
            .map(|(_, visible)| *visible)
            .or_else(|| {
                self.ui_badges
                    .iter()
                    .find(|badge| badge.name() == name)
                    .map(|badge| badge.is_visible())
            })
            .unwrap_or(false)
    }

    /// Rebuild the authored-name cache only at cold, committed scene boundaries.
    pub(crate) fn reset_ui_visibility(&mut self) {
        let tree = self
            .scene()
            .ui
            .as_ref()
            .map_or_else(UiTree::empty, UiTree::from_doc);
        self.ui_visibility.clear();
        self.ui_visibility.extend(
            tree.widgets()
                .named_nodes()
                .iter()
                .map(|entry| (entry.name, false)),
        );
        self.commit_ui_visibility(&tree);
    }

    fn commit_ui_visibility(&mut self, tree: &UiTree) {
        for (name, visible) in &mut self.ui_visibility {
            *visible = tree
                .widgets()
                .node_for_name(name.as_str())
                .is_some_and(|node| {
                    !tree.node_hidden(node)
                        && !tree.inside_closed_modal(node)
                        && !tree.widgets().widget_for_node(node).is_some_and(|widget| {
                            tree.widgets().slot(widget).is_some_and(|slot| {
                                slot.kind == super::WidgetKind::Modal
                                    && !tree.widgets().modal_is_open(widget)
                            })
                        })
                });
        }
    }

    /// Refresh a host's tree before input without consuming queued writes.
    /// Returns whether the host needs a fresh layout. A scene revision, not
    /// document equality, identifies replacement (including push and pop).
    pub fn sync_ui(&self, tree: &mut Option<UiTree>) -> bool {
        if self.scene().ui.is_none() && self.ui_badges.is_empty() && self.overlay.text().is_none() {
            let changed = tree.is_some();
            *tree = None;
            return changed;
        }
        if let Some(current) = tree
            && current.scene_revision == Some(self.scene_revision())
        {
            return current.sync_content(self);
        }
        *tree = Some(UiTree::for_scene(self));
        true
    }

    /// Reconcile structure, apply queued writes once, and consume even misses
    /// (including a missing UI). Returns the number applied to this tree.
    /// Hosts then call `update` and `update_world_pins` with their frame inputs.
    pub fn present_ui(&mut self, tree: &mut Option<UiTree>) -> usize {
        self.sync_ui(tree);
        let applied = if let Some(tree) = tree {
            let applied = tree.apply_pending_with_misses(self);
            tree.save_badges(&mut self.ui_badges);
            self.commit_ui_visibility(tree);
            tree.applied_revision = None;
            applied
        } else {
            for entry in self.ui_mutations.entries() {
                self.record_missed_name_lookup(entry.value.kind_label(), entry.name.as_str());
            }
            0
        };
        self.ui_mutations.clear();
        applied
    }
}

impl UiTree {
    fn for_scene(app: &GameApp) -> Self {
        let mut tree = app
            .scene()
            .ui
            .as_ref()
            .map_or_else(Self::empty, Self::from_doc);
        tree.scene_revision = Some(app.scene_revision());
        tree.sync_content(app);
        tree
    }

    /// Rebind assets in place: replacing the tree would lose captures, live
    /// control values and edits already consumed by an earlier presentation.
    fn sync_content(&mut self, app: &GameApp) -> bool {
        self.overlay.set_text(app.overlay_text());
        let badges_changed = self.sync_badges(&app.ui_badges);
        let revision = app.asset_revision();
        if self.scene_revision.is_none() || self.asset_revision == Some(revision) {
            return badges_changed;
        }
        resolve_images(self, app);
        self.asset_revision = Some(revision);
        true
    }

    /// Read-only snapshots may be constructed and then prepared from the
    /// same queue. Do not replay those writes over subsequent input.
    pub(super) fn apply_pending(&mut self, app: &GameApp) -> usize {
        let queue = app.ui_mutations();
        if queue.is_empty() || self.applied_revision == Some(queue.revision()) {
            return 0;
        }
        self.applied_revision = Some(queue.revision());
        self.apply_mutations_with(queue, app.exclusive_modals(), |_, _| {})
    }

    pub(super) fn apply_pending_with_misses(&mut self, app: &GameApp) -> usize {
        let queue = app.ui_mutations();
        if queue.is_empty() || self.applied_revision == Some(queue.revision()) {
            return 0;
        }
        self.applied_revision = Some(queue.revision());
        self.apply_mutations_with(queue, app.exclusive_modals(), |kind, name| {
            app.record_missed_name_lookup(kind, name);
        })
    }

    pub(super) fn prepare_snapshot(&mut self, app: &GameApp) {
        if self
            .scene_revision
            .is_some_and(|r| r != app.scene_revision())
        {
            *self = Self::for_scene(app);
        } else {
            self.sync_content(app);
        }
        self.apply_pending(app);
    }
}
