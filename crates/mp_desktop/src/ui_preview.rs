//! Desktop-preview styled UI: owns the preview `UiTree`, theme, font cache
//! and per-pass batches so `lib.rs` only calls `sync/touch/step/prepare`.
//! Mirrors the Android player host's Base/Scroll/Overlay submission.

use mp_platform::SafeAreaInsets;
use mp_render_2d::{QuadBatch, ScissorRect, ViewportRect};
use mp_runtime::ui::{FontRef, MAX_WIDGETS, UiPass, UiTheme, emit_ui_pass, scroll_widgets};
use mp_runtime::{GameApp, TouchEvent, UiTree, WidgetEventSink};
use mp_schema::UiDoc;
use mp_schema::assets::MsdfFontMeta;

pub struct UiPreview {
    tree: Option<UiTree>,
    theme: UiTheme,
    font: Option<(MsdfFontMeta, String)>,
    last_doc: Option<UiDoc>,
    scroll_batch: QuadBatch,
    overlay_batch: QuadBatch,
    scroll_passes: [(u16, Option<ScissorRect>); MAX_WIDGETS],
    scroll_count: usize,
}

impl UiPreview {
    pub fn new() -> Self {
        Self {
            tree: None,
            theme: UiTheme::default(),
            font: None,
            last_doc: None,
            scroll_batch: QuadBatch::with_capacity(1024),
            overlay_batch: QuadBatch::with_capacity(1024),
            scroll_passes: [(0, None); MAX_WIDGETS],
            scroll_count: 0,
        }
    }

    /// Rebuild the tree/theme/font when the scene's UI document changed.
    pub fn sync(&mut self, app: &GameApp) {
        let doc = app.scene().ui.as_ref();
        if doc == self.last_doc.as_ref() {
            return;
        }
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
        self.font = app
            .first_font()
            .map(|asset| (asset.meta.clone(), asset.reference.clone()));
    }

    /// Route a canvas-space touch. Returns true when a widget consumed it.
    pub fn touch(&mut self, app: &GameApp, event: TouchEvent, sink: &mut WidgetEventSink) -> bool {
        self.sync(app);
        match &mut self.tree {
            Some(tree) => tree.apply_touch(event, sink),
            None => false,
        }
    }

    /// Back (Escape on desktop): dismiss the top modal if one is open.
    pub fn back(&mut self, app: &GameApp, sink: &mut WidgetEventSink) -> bool {
        self.sync(app);
        match &mut self.tree {
            Some(tree) => tree.handle_back(sink),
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
        let canvas_f = [canvas.0 as f32, canvas.1 as f32];
        let font = self.font.as_ref().and_then(|(meta, reference)| {
            app.font_asset(reference).map(|asset| FontRef {
                meta,
                slot: asset.texture_slot_id,
            })
        });
        let Some(tree) = &mut self.tree else {
            return;
        };
        tree.update(canvas_f, insets);
        emit_ui_pass(
            tree,
            &self.theme,
            font,
            canvas_f,
            insets,
            UiPass::Base,
            base,
        );
        self.overlay_batch.clear();
        emit_ui_pass(
            tree,
            &self.theme,
            font,
            canvas_f,
            insets,
            UiPass::Overlay,
            &mut self.overlay_batch,
        );
        let mut ids = [0u16; MAX_WIDGETS];
        let n = scroll_widgets(tree, &mut ids);
        for (i, id) in ids[..n].iter().enumerate() {
            let scissor = tree
                .widgets()
                .slot(*id)
                .and_then(|slot| tree.rect(slot.node as usize))
                .and_then(|rect| ScissorRect::from_rect(rect, viewport, canvas, target));
            self.scroll_passes[i] = (*id, scissor);
        }
        self.scroll_count = n;
    }

    pub fn scroll_count(&self) -> usize {
        self.scroll_count
    }

    pub fn scroll_pass(&self, index: usize) -> (u16, Option<ScissorRect>) {
        self.scroll_passes[index]
    }

    /// Emit one scroll container's children (offset applied) into its batch.
    pub fn emit_scroll(
        &mut self,
        app: &GameApp,
        id: u16,
        canvas: [f32; 2],
        insets: SafeAreaInsets,
    ) {
        self.scroll_batch.clear();
        if let Some(tree) = &self.tree {
            let font = self.font.as_ref().and_then(|(meta, reference)| {
                app.font_asset(reference).map(|asset| FontRef {
                    meta,
                    slot: asset.texture_slot_id,
                })
            });
            emit_ui_pass(
                tree,
                &self.theme,
                font,
                canvas,
                insets,
                UiPass::Scroll(id),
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
