//! Per-frame 3D + 2D HUD command recording for the browser hybrid render host.

use mp_render::{FrameStatus, LoadOp, RenderManager};
use mp_render_2d::{CameraView, Font, QuadBatch, QuadInstance, Renderer2D};
use mp_render_3d::{DepthOps3D, MaterialId, MeshSlice3D, Renderer3D, SceneUniform};

use crate::hybrid::{Hybrid3DFrame, Hybrid3DView};
use crate::hybrid_plan::{HybridDispatchPlan, plan_hybrid_dispatch};

/// Invoke the caller's frame callback and submit the 3D scene followed by the 2D HUD.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_hybrid_frame<S, F>(
    manager: &mut RenderManager,
    renderer2d: &mut Renderer2D,
    renderer3d: &mut Renderer3D,
    default_mesh: MeshSlice3D,
    default_material: MaterialId,
    user_state: &mut S,
    font: &Font,
    font_slot: u32,
    batch: &mut QuadBatch,
    quads: &mut Vec<QuadInstance>,
    width: u32,
    height: u32,
    delta_seconds: f32,
    app: &mp_runtime::GameApp,
    frame_cb: &mut F,
) -> FrameStatus
where
    F: for<'a> FnMut(&Hybrid3DView<'a>, &mut S, &mut Vec<QuadInstance>) -> Hybrid3DFrame,
{
    quads.clear();
    let mut frame = {
        let view = Hybrid3DView {
            font,
            font_slot,
            default_mesh,
            default_material,
            width,
            height,
            delta_seconds,
            app,
        };
        frame_cb(&view, user_state, quads)
    };
    batch.clear();
    batch.extend(quads.iter().copied());
    let clear_color = frame.clear_color;
    let camera2d = CameraView {
        x: width as f32 * 0.5,
        y: height as f32 * 0.5,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    let dispatch = plan_hybrid_dispatch(
        frame
            .draw_list
            .as_ref()
            .map(|dl| dl.item_count().saturating_add(dl.instanced_batch_count())),
    );
    let aspect = width as f32 / height.max(1) as f32;
    let scene_uniform = if matches!(dispatch, HybridDispatchPlan::MultiObject(_)) {
        let camera = frame.camera.unwrap_or_default();
        let light = frame
            .directional_light_3d
            .map(mp_render_3d::DirectionalLight3D::to_legacy)
            .or(frame.light)
            .unwrap_or_default();
        SceneUniform::new(&camera, aspect, &light)
    } else {
        frame.scene
    };
    renderer3d.set_scene_uniform(scene_uniform);
    if matches!(dispatch, HybridDispatchPlan::SingleObject) {
        renderer3d.set_object_uniform(frame.object);
    }
    manager.render_frame_with_clear(false, |ctx| {
        renderer3d.begin_frame();
        match dispatch {
            HybridDispatchPlan::MultiObject(_) => {
                if let Some(draw_list) = frame.draw_list.as_mut() {
                    let camera = frame.camera.unwrap_or_default();
                    if frame.light_rig.is_some() || frame.directional_light_3d.is_some() {
                        let rig = frame.light_rig.unwrap_or_default();
                        let dir_light = frame.directional_light_3d.unwrap_or_else(|| {
                            mp_render_3d::DirectionalLight3D::from(frame.light.unwrap_or_default())
                        });
                        renderer3d.draw_list_lit(
                            ctx.backend,
                            ctx.cmd,
                            ctx.target,
                            width,
                            height,
                            &camera,
                            &dir_light,
                            &rig,
                            draw_list,
                            LoadOp::Clear(clear_color),
                            DepthOps3D::CLEAR_DISCARD,
                        );
                    } else {
                        let light = frame.light.unwrap_or_default();
                        renderer3d.draw_list(
                            ctx.backend,
                            ctx.cmd,
                            ctx.target,
                            width,
                            height,
                            &camera,
                            &light,
                            draw_list,
                            LoadOp::Clear(clear_color),
                            DepthOps3D::CLEAR_DISCARD,
                        );
                    }
                }
            }
            HybridDispatchPlan::SingleObject => {
                renderer3d.draw_frame(
                    ctx.backend,
                    ctx.cmd,
                    ctx.target,
                    width,
                    height,
                    LoadOp::Clear(clear_color),
                );
            }
            HybridDispatchPlan::EmptyDrawList => {
                ctx.cmd
                    .clear_target("mp-web-hybrid-clear", ctx.target, clear_color);
            }
        }
        renderer2d.begin_frame();
        renderer2d.record(
            ctx.backend,
            ctx.cmd,
            ctx.target,
            (width, height),
            camera2d,
            None,
            batch,
        );
    })
}
