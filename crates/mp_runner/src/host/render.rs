//! Shared offscreen path for compiled snapshots, crops and shot batches.

use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::render::{FrameContext, TextureFormat};
use mp_runtime::ui::{UiDiagnostics, UiTree, render_headless_ui, ui_diagnostics_for, ui_style_for};
use mp_runtime::{GameApp, GamePlugin, RenderStage};

use super::{Args, RunnerError, check_frame_depth, upload_assets};

const FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayerMode {
    All,
    GameplayOnly,
    UiOnly,
}

pub(crate) fn new_stage<G: GamePlugin>(
    plugin: &G,
    renderer: &mut HeadlessRenderer,
) -> Option<Box<dyn RenderStage>> {
    plugin.render_stage(renderer.backend_mut(), FORMAT)
}

pub(crate) fn render_snapshot<G: GamePlugin>(
    app: &mut GameApp,
    plugin: &G,
    args: &Args,
    renderer: &mut HeadlessRenderer,
    size: (u32, u32),
    layer_mode: LayerMode,
) -> Result<(Vec<u8>, Option<UiDiagnostics>), RunnerError> {
    let mut stage = new_stage(plugin, renderer);
    render_frame(app, args, renderer, &mut stage, size, layer_mode, |app| {
        let mut ui = None;
        app.present_headless_ui(&mut ui);
        ui
    })
}

/// A replay hands back its live HUD instead of presenting a second time.
pub(crate) fn render_frame(
    app: &mut GameApp,
    args: &Args,
    renderer: &mut HeadlessRenderer,
    stage: &mut Option<Box<dyn RenderStage>>,
    (width, height): (u32, u32),
    layer_mode: LayerMode,
    hud: impl FnOnce(&mut GameApp) -> Option<UiTree>,
) -> Result<(Vec<u8>, Option<UiDiagnostics>), RunnerError> {
    let _textures = upload_assets(app, renderer)?;
    let canvas = app.canvas_size();
    let viewport = Some(fit_viewport(
        width,
        height,
        canvas.0 as f32 / canvas.1 as f32,
    ));
    if layer_mode == LayerMode::UiOnly {
        renderer.render(app.clear_color(), &[], canvas, app.camera_view(), viewport);
    } else {
        let mut quads = Vec::with_capacity(4096);
        app.quads_into(&mut quads);
        if let Some(stage) = stage.as_mut() {
            renderer.gpu().take_depth_failed();
            stage.prepare(app, width, height);
            let stage_clears = stage.clears_color();
            let camera = app.camera_view();
            let clear = app.clear_color();
            renderer.render_with_clear(
                (!stage_clears).then_some(clear),
                |backend, cmd, target_ref, r2d, batch| {
                    stage.draw(&mut FrameContext {
                        backend,
                        cmd,
                        target: target_ref,
                        format: FORMAT,
                        width,
                        height,
                        clear_this_pass: stage_clears,
                        clear_color: clear,
                    });
                    batch.clear();
                    batch.extend(quads.iter().copied());
                    r2d.record(backend, cmd, target_ref, canvas, camera, viewport, batch);
                },
            );
            check_frame_depth(renderer, args)?;
        } else {
            renderer.render(
                app.clear_color(),
                &quads,
                canvas,
                app.camera_view(),
                viewport,
            );
        }
    }
    let ui_diag = if layer_mode == LayerMode::GameplayOnly {
        None
    } else {
        hud(app).map(|tree| {
            let (theme, font) = ui_style_for(app);
            let mut diagnostics =
                ui_diagnostics_for(&tree, &theme, font, [canvas.0 as f32, canvas.1 as f32]);
            diagnostics.dropped_gesture_count = app.dropped_gesture_count();
            diagnostics.dropped_buffered_touches = app.dropped_buffered_touches();
            diagnostics.dropped_stroke_events = app.dropped_stroke_events();
            diagnostics.dropped_colliders = app.dropped_colliders();
            diagnostics.dropped_tweens = app.dropped_tweens();
            diagnostics.dropped_timelines = app.dropped_timelines();
            diagnostics.dropped_anim_events = app.dropped_anim_events();
            render_headless_ui(
                renderer,
                &tree,
                &theme,
                font,
                canvas,
                app.camera_view(),
                viewport,
                app.safe_area(),
            );
            diagnostics
        })
    };
    let rgba = renderer
        .read_rgba()
        .map_err(|error| RunnerError::toolchain(error.to_string()))?;
    Ok((rgba, ui_diag))
}
