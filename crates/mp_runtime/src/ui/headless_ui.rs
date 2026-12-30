//! Shared styled-UI headless rendering for `mp snap` (CLI + runner parity).
//!
//! Builds the tree/theme/font for a scene's authored UI and records the
//! Base / scissored-Scroll / Overlay passes into a `HeadlessRenderer` after
//! the entity pass.

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use mp_platform::SafeAreaInsets;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use mp_render_2d::{CameraView, HeadlessRenderer, QuadBatch, ScissorRect, ViewportRect};

use super::diagnostics::UiDiagnostics;
use super::render::FontRef;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use super::render::{UiPass, emit_middle, emit_top, emit_ui_pass, middle_passes};
use super::theme::UiTheme;
use super::tree::UiTree;

use crate::GameApp;

impl GameApp {
    /// Advance a persistent headless presentation, including layout and pins.
    /// Unlike read-only diagnostic snapshots this consumes the pending queue.
    pub fn present_headless_ui(&mut self, tree: &mut Option<UiTree>) {
        self.present_ui(tree);
        if let Some(tree) = tree {
            let (w, h) = self.canvas_size();
            tree.update([w as f32, h as f32], self.safe_area());
            tree.update_world_pins(self);
        }
    }
}

/// Build a read-only `(tree, theme, font)` snapshot, including badge-only HUDs.
pub fn styled_ui_for(app: &GameApp) -> Option<(UiTree, UiTheme, Option<FontRef<'_>>)> {
    let tree = super::image::ui_tree_for(app)?;
    let (theme, font) = ui_style_for(app);
    Some((tree, theme, font))
}

/// Resolve the current theme and font without replacing a live host tree.
pub fn ui_style_for(app: &GameApp) -> (UiTheme, Option<FontRef<'_>>) {
    let theme = app
        .scene()
        .ui
        .as_ref()
        .and_then(|doc| doc.theme.as_ref())
        .map(UiTheme::from_def)
        .unwrap_or_default();
    let font = app.ui_font_asset().map(|asset| FontRef {
        meta: &asset.meta,
        slot: asset.texture_slot_id,
    });
    (theme, font)
}

/// Diagnostics for `app`'s UI at `canvas` size (tree layout must be fresh:
/// callers run `tree.update(..)` first via [`prepare_ui`]).
pub fn ui_diagnostics_for(
    tree: &UiTree,
    theme: &UiTheme,
    font: Option<FontRef<'_>>,
    canvas: [f32; 2],
) -> UiDiagnostics {
    super::diagnostics::diagnose_ui(tree, theme, font, canvas)
}

/// Lay the tree out for a headless frame (mutations, canvas, scene safe area).
pub fn prepare_ui(tree: &mut UiTree, app: &GameApp, canvas: (u32, u32)) {
    tree.prepare_snapshot(app);
    tree.update([canvas.0 as f32, canvas.1 as f32], app.safe_area());
    tree.update_world_pins(app);
}

/// Record Base, per-scroll scissored, and Overlay passes (no clear).
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[allow(clippy::too_many_arguments)]
pub fn render_headless_ui(
    renderer: &mut HeadlessRenderer,
    tree: &UiTree,
    theme: &UiTheme,
    font: Option<FontRef<'_>>,
    canvas: (u32, u32),
    camera: CameraView,
    viewport: Option<ViewportRect>,
    insets: SafeAreaInsets,
) {
    let canvas_f = [canvas.0 as f32, canvas.1 as f32];
    let mut batch = QuadBatch::with_capacity(1024);
    emit_ui_pass(
        tree,
        theme,
        font,
        canvas_f,
        insets,
        UiPass::Base,
        &mut batch,
    );
    renderer.render_pass(None, batch.instances(), canvas, camera, viewport, None);

    for pass in middle_passes(tree) {
        let scissor = match pass {
            UiPass::Scroll(id) => Some(
                tree.scroll_clip(id)
                    .and_then(|rect| {
                        ScissorRect::from_rect(rect, viewport, canvas, renderer.size())
                    })
                    .unwrap_or_default(),
            ),
            _ => None,
        };
        batch.clear();
        emit_middle(tree, theme, font, canvas_f, pass, &mut batch);
        renderer.render_pass(None, batch.instances(), canvas, camera, viewport, scissor);
    }

    batch.clear();
    emit_top(tree, theme, font, canvas_f, insets, &mut batch);
    renderer.render_pass(None, batch.instances(), canvas, camera, viewport, None);
}
