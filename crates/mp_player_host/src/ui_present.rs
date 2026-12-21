//! Styled-UI presentation pass for the player host (extracted from
//! `android_host` to keep that file modular): entity quads, then Base,
//! scissored Scroll and Overlay UI passes in one encoder submission.

use mp_render::{FrameStatus, RenderManager};
use mp_render_2d::{CameraView, ScissorRect, ViewportRect, fit_viewport};
use mp_runtime::ui::{FontRef, UiPass, emit_middle, emit_top, emit_ui_pass, middle_passes};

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
        ui.apply_mutations(host.app.ui_mutations());
        ui.update(canvas_f, insets);
        ui.update_world_pins(&host.app);
    }
    host.app.ui_mutations_mut().clear();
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

    let stage_clears = if let (Some(stage), Some((w, h))) = (host.render_stage.as_mut(), target) {
        stage.prepare(&host.app, w, h);
        stage.clears_color()
    } else {
        false
    };
    let PlayerHost {
        ui,
        ui_theme,
        ui_font,
        ui_base,
        ui_scroll,
        ui_overlay,
        batch,
        renderer: renderer2d,
        render_stage,
        ..
    } = host;
    let renderer2d = renderer2d.as_mut().expect("renderer initialized");
    let font = match (ui_font.as_ref(), font_slot) {
        (Some((meta, _)), Some(slot)) => Some(FontRef { meta, slot }),
        _ => None,
    };
    ui_base.clear();
    ui_scroll.clear();
    ui_overlay.clear();
    if let Some(tree) = ui.as_ref() {
        emit_ui_pass(
            tree,
            ui_theme,
            font,
            canvas_f,
            insets,
            UiPass::Base,
            ui_base,
        );

        emit_top(tree, ui_theme, font, canvas_f, insets, ui_overlay);
    }
    let ui_ref = ui.as_ref();
    Some(renderer.render_frame_with_clear(!stage_clears, |ctx| {
        if let Some(stage) = render_stage.as_mut() {
            stage.draw(ctx);
        }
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
            for pass in middle_passes(tree) {
                let scissor = match pass {
                    UiPass::Scroll(id) => Some(
                        tree.scroll_clip(id)
                            .and_then(|rect| {
                                target
                                    .and_then(|t| ScissorRect::from_rect(rect, viewport, canvas, t))
                            })
                            .unwrap_or_default(),
                    ),
                    _ => None,
                };
                ui_scroll.clear();
                emit_middle(tree, ui_theme, font, canvas_f, pass, ui_scroll);
                renderer2d.render_scissored_at(
                    ctx.device,
                    ctx.queue,
                    ctx.encoder,
                    ctx.view,
                    canvas,
                    camera,
                    viewport,
                    ui_scroll,
                    scissor,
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
