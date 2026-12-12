//! Shared styled-UI headless rendering for `mp snap` (CLI + runner parity).
//!
//! Builds the tree/theme/font for a scene's authored UI and records the
//! Base / scissored-Scroll / Overlay passes into a `HeadlessRenderer` after
//! the entity pass.

use mp_platform::SafeAreaInsets;
use mp_render_2d::{CameraView, HeadlessRenderer, QuadBatch, ScissorRect, ViewportRect};

use super::diagnostics::UiDiagnostics;
use super::render::{FontRef, UiPass, emit_ui_pass, scroll_widgets};
use super::theme::UiTheme;
use super::tree::UiTree;
use super::widgets::MAX_WIDGETS;
use crate::GameApp;

/// Build `(tree, theme, font)` for `app`'s authored UI, if it has one.
pub fn styled_ui_for(app: &GameApp) -> Option<(UiTree, UiTheme, Option<FontRef<'_>>)> {
    let doc = app.scene().ui.as_ref()?;
    let tree = super::image::ui_tree_for(app)?;
    let theme = doc
        .theme
        .as_ref()
        .map(UiTheme::from_def)
        .unwrap_or_default();
    let font = app.first_font().map(|asset| FontRef {
        meta: &asset.meta,
        slot: asset.texture_slot_id,
    });
    Some((tree, theme, font))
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

/// Lay the tree out for a headless frame (canvas + scene safe area).
pub fn prepare_ui(tree: &mut UiTree, app: &GameApp, canvas: (u32, u32)) {
    tree.update([canvas.0 as f32, canvas.1 as f32], app.safe_area());
}

/// Record Base, per-scroll scissored, and Overlay passes (no clear).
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

    let mut ids = [0u16; MAX_WIDGETS];
    let n = scroll_widgets(tree, &mut ids);
    for id in &ids[..n] {
        let scissor = tree
            .widgets()
            .slot(*id)
            .and_then(|slot| tree.rect(slot.node as usize))
            .and_then(|rect| ScissorRect::from_rect(rect, viewport, canvas, renderer.size()));
        batch.clear();
        emit_ui_pass(
            tree,
            theme,
            font,
            canvas_f,
            insets,
            UiPass::Scroll(*id),
            &mut batch,
        );
        renderer.render_pass(None, batch.instances(), canvas, camera, viewport, scissor);
    }

    batch.clear();
    emit_ui_pass(
        tree,
        theme,
        font,
        canvas_f,
        insets,
        UiPass::Overlay,
        &mut batch,
    );
    renderer.render_pass(None, batch.instances(), canvas, camera, viewport, None);
}
