//! Styled-UI presentation pass for the player host (extracted from
//! `android_host` to keep that file modular): entity quads, then Base,
//! scissored Scroll and Overlay UI passes in one encoder submission.

use mp_render::{FrameStatus, RenderManager};
use mp_render_2d::{CameraView, ScissorRect, ViewportRect, fit_viewport};
use mp_runtime::ui::{FontRef, MAX_WIDGETS, UiPass, emit_ui_pass, scroll_widgets};

use crate::android_host::PlayerHost;
pub(crate) fn present_player(
    host: &mut PlayerHost,
    renderer: &mut RenderManager,
) -> Option<FrameStatus> {
    let target = renderer.size();
    host.insets.set_surface(target);
    host.app.set_surface_size(host.insets.surface_size());
    if !host.ensure_renderer(renderer) {
        return None;
    }
    let canvas = host.app.canvas_size();
    let canvas_f = [canvas.0 as f32, canvas.1 as f32];
    // Surface loss during rotation retains the last non-empty inset conversion.
    host.app.set_safe_area(host.insets.canvas_area(canvas));
    let insets = host.app.safe_area();
    if let Some(ui) = &mut host.ui {
        ui.update(canvas_f, insets);
    }
    let camera: CameraView = host.app.camera_view();
    let viewport: Option<ViewportRect> = target.map(|(width, height)| {
        fit_viewport(width, height, canvas.0 as f32 / canvas.1.max(1) as f32)
    });
    renderer.set_clear_color(host.app.clear_color());
    host.app.quads_into(&mut host.quads);
    host.batch.clear();
    host.batch.extend(host.quads.iter().copied());

    // Resolve the UI font slot live (textures may have been re-uploaded).
    let font_slot = host
        .ui_font
        .as_ref()
        .and_then(|(_, reference)| host.app.font_asset(reference))
        .map(|asset| asset.texture_slot_id);

    let PlayerHost {
        ui,
        ui_theme,
        ui_font,
        ui_base,
        ui_scroll,
        ui_overlay,
        batch,
        renderer: renderer2d,
        ..
    } = host;
    let renderer2d = renderer2d.as_mut().expect("renderer initialized");
    let font = match (ui_font.as_ref(), font_slot) {
        (Some((meta, _)), Some(slot)) => Some(FontRef { meta, slot }),
        _ => None,
    };
    let mut scroll_ids = [0u16; MAX_WIDGETS];
    let scroll_count = match ui.as_ref() {
        Some(tree) => scroll_widgets(tree, &mut scroll_ids),
        None => 0,
    };
    let mut scroll_scissors = [None; MAX_WIDGETS];
    if let Some(tree) = ui.as_ref() {
        for (slot_i, id) in scroll_ids[..scroll_count].iter().enumerate() {
            let rect = tree
                .widgets()
                .slot(*id)
                .and_then(|slot| tree.rect(slot.node as usize));
            scroll_scissors[slot_i] = rect.and_then(|rect| {
                target.and_then(|t| ScissorRect::from_rect(rect, viewport, canvas, t))
            });
        }
    }
    if let Some(tree) = ui.as_ref() {
        ui_base.clear();
        emit_ui_pass(
            tree,
            ui_theme,
            font,
            canvas_f,
            insets,
            UiPass::Base,
            ui_base,
        );
        ui_overlay.clear();
        emit_ui_pass(
            tree,
            ui_theme,
            font,
            canvas_f,
            insets,
            UiPass::Overlay,
            ui_overlay,
        );
    }
    let ui_ref = ui.as_ref();
    Some(renderer.render_frame_with(|ctx| {
        renderer2d.render(
            ctx.device,
            ctx.queue,
            ctx.encoder,
            ctx.view,
            canvas,
            camera,
            viewport,
            batch,
        );
        renderer2d.render_scissored_at(
            ctx.device,
            ctx.queue,
            ctx.encoder,
            ctx.view,
            canvas,
            camera,
            viewport,
            ui_base,
            None,
            batch.len() as u32,
        );
        let mut first_instance = (batch.len() + ui_base.len()) as u32;
        if let Some(tree) = ui_ref {
            for (i, id) in scroll_ids[..scroll_count].iter().enumerate() {
                ui_scroll.clear();
                emit_ui_pass(
                    tree,
                    ui_theme,
                    font,
                    canvas_f,
                    insets,
                    UiPass::Scroll(*id),
                    ui_scroll,
                );
                renderer2d.render_scissored_at(
                    ctx.device,
                    ctx.queue,
                    ctx.encoder,
                    ctx.view,
                    canvas,
                    camera,
                    viewport,
                    ui_scroll,
                    scroll_scissors[i],
                    first_instance,
                );
                first_instance += ui_scroll.len() as u32;
            }
        }
        renderer2d.render_scissored_at(
            ctx.device,
            ctx.queue,
            ctx.encoder,
            ctx.view,
            canvas,
            camera,
            viewport,
            ui_overlay,
            None,
            first_instance,
        );
    }))
}
