//! Ordered Base, scissored Scroll, and Overlay HUD pass submission for the
//! browser 2D render host, mirroring the Android player host.

use mp_render::wgpu::{CommandEncoder, Device, Queue, TextureView};
use mp_render_2d::{CameraView, QuadBatch, Renderer2D, ScissorRect, ViewportRect};
use mp_runtime::ui::{UiPass, emit_middle, emit_top, emit_ui_pass, middle_passes, ui_style_for};

/// Emit and draw the ordered Base, scissored Scroll, and Overlay HUD passes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_ui_passes(
    app: &mp_runtime::GameApp,
    ui: Option<&mp_runtime::UiTree>,
    canvas: (u32, u32),
    target: (u32, u32),
    camera: CameraView,
    viewport: Option<ViewportRect>,
    insets: mp_platform::SafeAreaInsets,
    device: &Device,
    queue: &Queue,
    encoder: &mut CommandEncoder,
    view: &TextureView,
    renderer2d: &mut Renderer2D,
    first_instance: u32,
    ui_base: &mut QuadBatch,
    ui_scroll: &mut QuadBatch,
    ui_overlay: &mut QuadBatch,
) {
    ui_base.clear();
    ui_scroll.clear();
    ui_overlay.clear();
    let Some(tree) = ui else {
        return;
    };
    let canvas_f = [canvas.0 as f32, canvas.1 as f32];
    let (ui_theme, font) = ui_style_for(app);
    emit_ui_pass(
        tree,
        &ui_theme,
        font,
        canvas_f,
        insets,
        UiPass::Base,
        ui_base,
    );
    emit_top(tree, &ui_theme, font, canvas_f, insets, ui_overlay);
    let mut next_instance = first_instance;
    renderer2d.render_scissored_at(
        device,
        queue,
        encoder,
        view,
        canvas,
        camera,
        viewport,
        ui_base,
        None,
        next_instance,
    );
    next_instance = next_instance.saturating_add(ui_base.len() as u32);
    for pass in middle_passes(tree) {
        let scissor = match pass {
            UiPass::Scroll(id) => Some(
                tree.scroll_clip(id)
                    .and_then(|rect| ScissorRect::from_rect(rect, viewport, canvas, target))
                    .unwrap_or_default(),
            ),
            _ => None,
        };
        ui_scroll.clear();
        emit_middle(tree, &ui_theme, font, canvas_f, pass, ui_scroll);
        renderer2d.render_scissored_at(
            device,
            queue,
            encoder,
            view,
            canvas,
            camera,
            viewport,
            ui_scroll,
            scissor,
            next_instance,
        );
        next_instance = next_instance.saturating_add(ui_scroll.len() as u32);
    }
    renderer2d.render_scissored_at(
        device,
        queue,
        encoder,
        view,
        canvas,
        camera,
        viewport,
        ui_overlay,
        None,
        next_instance,
    );
}
