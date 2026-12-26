//! Styled-UI presentation pass for the player host: entity quads, then Base,
//! scissored Scroll and Overlay UI passes in one command list submission.

use mp_render::{CommandList, FrameStatus, GpuBackend, RenderManager, RenderTargetRef};
use mp_render_2d::{CameraView, ScissorRect, ViewportRect, fit_viewport};
use mp_runtime::ui::{UiPass, emit_middle, emit_top, emit_ui_pass, middle_passes, ui_style_for};

use crate::android_host::PlayerHost;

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
    backend: &mut dyn GpuBackend,
    cmd: &mut CommandList,
    rt: RenderTargetRef,
    renderer2d: &mut mp_render_2d::Renderer2D,
    first_instance: u32,
    ui_base: &mut mp_render_2d::QuadBatch,
    ui_scroll: &mut mp_render_2d::QuadBatch,
    ui_overlay: &mut mp_render_2d::QuadBatch,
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
    renderer2d.record_scissored_at(
        backend,
        cmd,
        rt,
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
        renderer2d.record_scissored_at(
            backend,
            cmd,
            rt,
            canvas,
            camera,
            viewport,
            ui_scroll,
            scissor,
            next_instance,
        );
        next_instance = next_instance.saturating_add(ui_scroll.len() as u32);
    }
    renderer2d.record_scissored_at(
        backend,
        cmd,
        rt,
        canvas,
        camera,
        viewport,
        ui_overlay,
        None,
        next_instance,
    );
}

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
    host.app
        .set_safe_area(host.insets.canvas_area_for(host.viewport_mode, canvas));
    let insets = host.app.safe_area();
    host.app.present_ui(&mut host.ui);
    if let Some(ui) = &mut host.ui {
        ui.update(canvas_f, insets);
        ui.update_world_pins(&host.app);
    }
    let camera: CameraView = host.app.camera_view();
    let viewport: Option<ViewportRect> = target.map(|(width, height)| match host.viewport_mode {
        crate::ViewportMode::EdgeToEdge => ViewportRect {
            x: 0.0,
            y: 0.0,
            width: width as f32,
            height: height as f32,
        },
        crate::ViewportMode::Letterbox => {
            fit_viewport(width, height, canvas.0 as f32 / canvas.1.max(1) as f32)
        }
    });
    renderer.set_clear_color(host.app.clear_color());
    host.app.quads_into(&mut host.quads);
    host.batch.clear();
    host.batch.extend(host.quads.iter().copied());

    let stage_clears = if let (Some(stage), Some((w, h))) = (host.render_stage.as_mut(), target) {
        stage.prepare(&host.app, w, h);
        stage.clears_color()
    } else {
        false
    };
    let PlayerHost {
        app,
        ui,
        ui_base,
        ui_scroll,
        ui_overlay,
        batch,
        renderer: renderer2d,
        render_stage,
        ..
    } = host;
    let renderer2d = renderer2d.as_mut().expect("renderer initialized");
    Some(renderer.render_frame_with_clear(!stage_clears, |ctx| {
        renderer2d.begin_frame();
        if let Some(stage) = render_stage.as_mut() {
            stage.draw(ctx);
        }
        renderer2d.record(
            ctx.backend,
            ctx.cmd,
            ctx.target,
            canvas,
            camera,
            viewport,
            batch,
        );
        let first_instance = batch.len() as u32;
        draw_ui_passes(
            app,
            ui.as_ref(),
            canvas,
            (ctx.width, ctx.height),
            camera,
            viewport,
            insets,
            ctx.backend,
            ctx.cmd,
            ctx.target,
            renderer2d,
            first_instance,
            ui_base,
            ui_scroll,
            ui_overlay,
        );
    }))
}
