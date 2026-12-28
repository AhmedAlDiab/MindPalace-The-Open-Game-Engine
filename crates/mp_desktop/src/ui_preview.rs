//! Desktop-preview styled UI: owns the preview `UiTree`
//! and per-pass batches so `lib.rs` only calls `sync/touch/step/prepare`.
//! Mirrors the Android player host's Base/Scroll/Overlay submission.

use mp_platform::SafeAreaInsets;
use mp_render_2d::{QuadBatch, ScissorRect, ViewportRect};
use mp_runtime::ui::{
    MAX_WIDGETS, UiPass, emit_middle, emit_top, emit_ui_pass, middle_passes, ui_style_for,
};
use mp_runtime::{GameApp, TouchEvent, UiTree};

pub struct UiPreview {
    tree: Option<UiTree>,
    base_batch: QuadBatch,
    scroll_batch: QuadBatch,
    overlay_batch: QuadBatch,
    scroll_passes: [(UiPass, Option<ScissorRect>); MAX_WIDGETS + 1],
    scroll_count: usize,
}

impl UiPreview {
    pub fn new() -> Self {
        Self {
            tree: None,
            base_batch: QuadBatch::with_capacity(1024),
            scroll_batch: QuadBatch::with_capacity(1024),
            overlay_batch: QuadBatch::with_capacity(1024),
            scroll_passes: [(UiPass::Base, None); MAX_WIDGETS + 1],
            scroll_count: 0,
        }
    }

    /// Reconcile structural changes before input, without draining writes.
    pub fn sync(&mut self, app: &GameApp) {
        if app.sync_ui(&mut self.tree)
            && let Some(tree) = &mut self.tree
        {
            let (w, h) = app.canvas_size();
            tree.update([w as f32, h as f32], app.safe_area());
        }
    }

    /// Current laid-out rectangles, if a UI tree exists.
    pub fn layout(&self) -> Option<&mp_render_2d::UILayout> {
        self.tree.as_ref().map(|tree| tree.layout())
    }

    /// Route a canvas-space touch. Returns true when a widget consumed it.
    pub fn touch(&mut self, app: &mut GameApp, event: TouchEvent) -> bool {
        self.sync(app);
        match &mut self.tree {
            Some(tree) => {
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

    /// Layout + Base pass into `base_batch`, and prepare the scroll/overlay
    /// batches for the render closure without mixing UI into scene quads.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        app: &mut GameApp,
        canvas: (u32, u32),
        target: (u32, u32),
        viewport: Option<ViewportRect>,
        insets: SafeAreaInsets,
        _scene_batch: &mut QuadBatch,
    ) {
        app.present_ui(&mut self.tree);
        self.scroll_count = 0;
        self.base_batch.clear();
        self.overlay_batch.clear();
        self.scroll_batch.clear();
        let canvas_f = [canvas.0 as f32, canvas.1 as f32];
        let Some(tree) = &mut self.tree else {
            return;
        };
        let (theme, font) = ui_style_for(app);
        tree.update(canvas_f, insets);
        tree.update_world_pins(app);
        emit_ui_pass(
            tree,
            &theme,
            font,
            canvas_f,
            insets,
            UiPass::Base,
            &mut self.base_batch,
        );
        emit_top(
            tree,
            &theme,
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
            let (theme, font) = ui_style_for(app);
            emit_middle(tree, &theme, font, canvas, pass, &mut self.scroll_batch);
        }
    }

    pub fn base_batch_mut(&mut self) -> &mut QuadBatch {
        &mut self.base_batch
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
            &mut app,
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
            &mut app,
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
        let mut app = GameApp::from_scene(scene("preview layout", 320, 480), 1).unwrap();
        let mut preview = UiPreview::new();
        let mut base = QuadBatch::with_capacity(16);
        preview.prepare(
            &mut app,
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

    #[test]
    fn preview_consumes_once_and_keeps_input_across_badge_edits() {
        use mp_runtime::TouchPhase;

        let doc = mp_schema::validate_scene(
            "live.scene.json",
            r#"{"name":"live","canvas":{"width":200,"height":200},
                "ui":{"root":{"type":"toggle","name":"sound","label":"Sound","height":60}}}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(doc, 1).unwrap();
        let mut preview = UiPreview::new();
        let mut base = QuadBatch::with_capacity(16);
        let mut draw = |preview: &mut UiPreview, app: &mut GameApp| {
            base.clear();
            preview.prepare(
                app,
                (200, 200),
                (200, 200),
                None,
                SafeAreaInsets::ZERO,
                &mut base,
            );
            assert!(app.ui_mutations().is_empty());
            let widgets = preview.tree.as_ref().unwrap().widgets();
            widgets.slot(0).unwrap().toggle.on
        };
        assert!(app.ui_set_toggle("sound", true));
        preview.sync(&app);
        assert_eq!(app.ui_mutations().len(), 1);
        assert!(draw(&mut preview, &mut app));
        let touch = |phase| TouchEvent {
            pointer_id: 1,
            x: 100.,
            y: 12.,
            phase,
            timestamp_us: 0,
        };
        assert!(preview.touch(&mut app, touch(TouchPhase::Down)));
        let handle = app.ui_create_badge("tag", "live").unwrap();
        assert!(draw(&mut preview, &mut app));
        assert_eq!(preview.overlay_batch.len(), 1);
        assert!(preview.touch(&mut app, touch(TouchPhase::Up)));
        assert!(app.ui_remove(handle));
        assert!(!draw(&mut preview, &mut app));
        assert_eq!(preview.overlay_batch.len(), 0);
        assert!(app.ui_set_toggle("sound", true));
        assert!(draw(&mut preview, &mut app));
        app.reload_scene(app.scene().clone()).unwrap();
        assert!(!draw(&mut preview, &mut app));
    }

    #[test]
    fn prepare_keeps_scene_batch_free_of_base_ui_quads() {
        let doc = mp_schema::validate_scene(
            "hide_ui.scene.json",
            r#"{"name":"hide_ui","canvas":{"width":200,"height":200},
                "ui":{"root":{"type":"button","name":"play","label":"Play","height":60}}}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(doc, 1).unwrap();
        let mut preview = UiPreview::new();
        let mut scene_batch = QuadBatch::with_capacity(16);
        preview.prepare(
            &mut app,
            (200, 200),
            (200, 200),
            None,
            SafeAreaInsets::ZERO,
            &mut scene_batch,
        );
        assert!(scene_batch.is_empty(), "Base UI must not enter scene_batch");
        assert!(!preview.base_batch_mut().is_empty());
    }

    #[test]
    fn asset_reload_preserves_live_ui_state() {
        let doc = mp_schema::validate_scene(
            "asset_reload_ui.scene.json",
            r#"{"name":"asset_reload_ui","canvas":{"width":200,"height":200},
                "ui":{"root":{"type":"toggle","name":"sound","label":"Sound","height":60}}}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(doc, 1).unwrap();
        let mut preview = UiPreview::new();
        let mut base = QuadBatch::with_capacity(16);
        assert!(app.ui_set_toggle("sound", true));
        preview.prepare(
            &mut app,
            (200, 200),
            (200, 200),
            None,
            SafeAreaInsets::ZERO,
            &mut base,
        );
        assert!(
            preview
                .tree
                .as_ref()
                .unwrap()
                .widgets()
                .slot(0)
                .unwrap()
                .toggle
                .on
        );
        app.reload_assets().unwrap();
        preview.prepare(
            &mut app,
            (200, 200),
            (200, 200),
            None,
            SafeAreaInsets::ZERO,
            &mut base,
        );
        assert!(
            preview
                .tree
                .as_ref()
                .unwrap()
                .widgets()
                .slot(0)
                .unwrap()
                .toggle
                .on,
            "live UI toggle state must survive asset-only reloads"
        );
    }
}
