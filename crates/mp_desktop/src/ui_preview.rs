//! Desktop-preview styled UI: owns the preview `UiTree`, theme, font cache
//! and per-pass batches so `lib.rs` only calls `sync/touch/step/prepare`.
//! Mirrors the Android player host's Base/Scroll/Overlay submission.

use mp_platform::SafeAreaInsets;
use mp_render_2d::{QuadBatch, ScissorRect, ViewportRect};
use mp_runtime::ui::{
    FontRef, MAX_WIDGETS, UiPass, UiTheme, emit_middle, emit_top, emit_ui_pass, middle_passes,
};
use mp_runtime::{GameApp, TouchEvent, UiTree};
use mp_schema::UiDoc;
use mp_schema::assets::MsdfFontMeta;

pub struct UiPreview {
    tree: Option<UiTree>,
    theme: UiTheme,
    font: Option<(MsdfFontMeta, String)>,
    last_doc: Option<UiDoc>,
    last_asset_revision: u64,
    canvas_f: [f32; 2],
    insets: SafeAreaInsets,
    layout_valid: bool,
    scroll_batch: QuadBatch,
    overlay_batch: QuadBatch,
    scroll_passes: [(UiPass, Option<ScissorRect>); MAX_WIDGETS + 1],
    scroll_count: usize,
}

impl UiPreview {
    pub fn new() -> Self {
        Self {
            tree: None,
            theme: UiTheme::default(),
            font: None,
            last_doc: None,
            last_asset_revision: 0,
            canvas_f: [0.0, 0.0],
            insets: SafeAreaInsets::ZERO,
            layout_valid: false,
            scroll_batch: QuadBatch::with_capacity(1024),
            overlay_batch: QuadBatch::with_capacity(1024),
            scroll_passes: [(UiPass::Base, None); MAX_WIDGETS + 1],
            scroll_count: 0,
        }
    }

    /// Rebuild the tree/theme when the scene's UI document changed, and
    /// re-resolve the font when asset contents changed.
    pub fn sync(&mut self, app: &GameApp) {
        let doc = app.scene().ui.as_ref();
        let asset_revision = app.asset_revision();
        let doc_changed = doc != self.last_doc.as_ref();
        let assets_changed = asset_revision != self.last_asset_revision;
        if !doc_changed && !assets_changed {
            return;
        }
        if doc_changed {
            self.last_doc = doc.cloned();
            self.tree = if doc.is_some() {
                mp_runtime::ui::ui_tree_for(app)
            } else {
                None
            };
            self.theme = doc
                .and_then(|doc| doc.theme.as_ref())
                .map(UiTheme::from_def)
                .unwrap_or_default();
            self.layout_valid = false;
        }
        self.last_asset_revision = asset_revision;
        self.font = app
            .first_font()
            .map(|asset| (asset.meta.clone(), asset.reference.clone()));
    }

    /// Current laid-out rectangles, if a UI tree exists.
    pub fn layout(&self) -> Option<&mp_render_2d::UILayout> {
        self.tree.as_ref().map(|tree| tree.layout())
    }

    /// Route a canvas-space touch. Returns true when a widget consumed it.
    ///
    /// The hit map is only rebuilt by [`UiPreview::prepare`]; a touch that
    /// arrives before the next frame (or right after a resize) would otherwise
    /// be tested against stale rectangles. Re-layout first when it is stale.
    pub fn touch(&mut self, app: &mut GameApp, event: TouchEvent) -> bool {
        self.sync(app);
        match &mut self.tree {
            Some(tree) => {
                if !self.layout_valid {
                    tree.update(self.canvas_f, self.insets);
                    self.layout_valid = true;
                }
                tree.update_world_pins(app);
                tree.apply_touch(event, app.ui_events_mut())
            }
            None => false,
        }
    }

    /// Back (Escape on desktop): dismiss the top modal if one is open.
    pub fn back(&mut self, app: &mut GameApp) -> bool {
        self.sync(app);
        match &mut self.tree {
            Some(tree) => tree.handle_back(app.ui_events_mut()),
            None => false,
        }
    }

    /// Scroll inertia + toast expiry for one frame.
    pub fn step(&mut self, dt: f32) {
        if let Some(tree) = &mut self.tree {
            tree.step(dt);
        }
    }

    /// Layout + Base pass into `base` (already holding entity quads), and
    /// prepare the scroll/overlay batches for the render closure.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        app: &GameApp,
        canvas: (u32, u32),
        target: (u32, u32),
        viewport: Option<ViewportRect>,
        insets: SafeAreaInsets,
        base: &mut QuadBatch,
    ) {
        self.sync(app);
        self.scroll_count = 0;
        self.overlay_batch.clear();
        self.scroll_batch.clear();
        let canvas_f = [canvas.0 as f32, canvas.1 as f32];
        let font = self.font.as_ref().and_then(|(meta, reference)| {
            app.font_asset(reference).map(|asset| FontRef {
                meta,
                slot: asset.texture_slot_id,
            })
        });
        self.canvas_f = canvas_f;
        self.insets = insets;
        self.layout_valid = true;
        let Some(tree) = &mut self.tree else {
            return;
        };
        tree.update(canvas_f, insets);
        tree.update_world_pins(app);
        emit_ui_pass(
            tree,
            &self.theme,
            font,
            canvas_f,
            insets,
            UiPass::Base,
            base,
        );
        emit_top(
            tree,
            &self.theme,
            font,
            canvas_f,
            insets,
            &mut self.overlay_batch,
        );
        for pass in middle_passes(tree) {
            let clip = match pass {
                UiPass::Scroll(id) => Some(
                    tree.scroll_clip(id)
                        .and_then(|rect| ScissorRect::from_rect(rect, viewport, canvas, target))
                        .unwrap_or_default(),
                ),
                _ => None,
            };
            self.scroll_passes[self.scroll_count] = (pass, clip);
            self.scroll_count += 1;
        }
    }

    pub fn scroll_count(&self) -> usize {
        self.scroll_count
    }

    pub fn scroll_pass(&self, index: usize) -> (UiPass, Option<ScissorRect>) {
        self.scroll_passes[index]
    }

    /// Emit one scroll container's children (offset applied) into its batch.
    pub fn emit_scroll(
        &mut self,
        app: &GameApp,
        pass: UiPass,
        canvas: [f32; 2],
        _insets: SafeAreaInsets,
    ) {
        self.scroll_batch.clear();
        if let Some(tree) = &self.tree {
            let font = self.font.as_ref().and_then(|(meta, reference)| {
                app.font_asset(reference).map(|asset| FontRef {
                    meta,
                    slot: asset.texture_slot_id,
                })
            });
            emit_middle(
                tree,
                &self.theme,
                font,
                canvas,
                pass,
                &mut self.scroll_batch,
            );
        }
    }

    pub fn scroll_batch_mut(&mut self) -> &mut QuadBatch {
        &mut self.scroll_batch
    }

    pub fn overlay_batch_mut(&mut self) -> &mut QuadBatch {
        &mut self.overlay_batch
    }
}

impl Default for UiPreview {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(name: &str, width: u32, height: u32) -> mp_schema::Scene {
        let json = format!(
            r#"{{"name":"{name}","canvas":{{"width":{width},"height":{height}}},"ui":{{}}}}"#
        );
        mp_schema::validate_scene("preview.scene.json", &json).unwrap()
    }

    #[test]
    fn reload_without_ui_clears_both_preview_batches() {
        let mut app = GameApp::from_scene(scene("preview reload", 200, 200), 7).unwrap();
        let mut preview = UiPreview::new();
        let mut base = QuadBatch::with_capacity(16);
        preview.prepare(
            &app,
            (200, 200),
            (200, 200),
            None,
            SafeAreaInsets::default(),
            &mut base,
        );
        assert!(preview.tree.is_some());
        // Seed batches left by the previous UI render pass.
        preview.scroll_batch.push(Default::default());
        preview.overlay_batch.push(Default::default());
        preview.scroll_count = 1;
        let mut next = app.scene().clone();
        next.ui = None;
        app.reload_scene(next).unwrap();
        preview.prepare(
            &app,
            (200, 200),
            (200, 200),
            None,
            SafeAreaInsets::default(),
            &mut base,
        );
        assert!(preview.tree.is_none());
        assert_eq!(preview.scroll_count(), 0);
        assert!(preview.scroll_batch_mut().is_empty());
        assert!(preview.overlay_batch_mut().is_empty());
    }

    #[test]
    fn layout_is_available_after_prepare() {
        let app = GameApp::from_scene(scene("preview layout", 320, 480), 1).unwrap();
        let mut preview = UiPreview::new();
        let mut base = QuadBatch::with_capacity(16);
        preview.prepare(
            &app,
            (320, 480),
            (320, 480),
            None,
            SafeAreaInsets::ZERO,
            &mut base,
        );
        let root = preview.layout().and_then(|layout| layout.root()).unwrap();
        assert!((root.width - 320.0).abs() < 0.5);
        assert!((root.height - 480.0).abs() < 0.5);
    }
}
