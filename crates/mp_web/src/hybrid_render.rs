//! Async browser render host for the hybrid 3D scene and 2D HUD.

use mp_platform::AssetSource;
use mp_render::{FrameStatus, RenderManager, TextureFormat};
use mp_render_2d::{CameraView, Font, QuadBatch, QuadInstance, Renderer2D};
use mp_render_3d::{Pipeline3DConfig, Renderer3D, validate_baseline_3d};
use web_sys::HtmlCanvasElement;

use crate::WebBackend;
use crate::error::WebError;
use crate::hybrid::{Hybrid3DFrame, Hybrid3DView};

const HUD_CAPACITY: usize = 256;

struct HybridResources {
    manager: RenderManager,
    renderer2d: Renderer2D,
    renderer3d: Renderer3D,
    font: Font,
    font_slot: u32,
    format: TextureFormat,
    error_scope: u64,
}

async fn build_resources(
    canvas: HtmlCanvasElement,
    width: u32,
    height: u32,
    backend: WebBackend,
    source: &dyn AssetSource,
    font_path: &str,
) -> Result<HybridResources, WebError> {
    let mut manager = RenderManager::new_browser(backend.into()).await;
    manager
        .init_canvas(canvas, width, height)
        .await
        .map_err(|error| {
            WebError::new(format!(
                "canvas initialization failed for backend {}: {error}",
                backend.as_str()
            ))
        })?;
    let error_scope = manager
        .gpu()
        .map(|gpu| {
            let scope = u64::from(gpu.device_id().get());
            gpu.device
                .on_uncaptured_error(std::sync::Arc::new(move |error| {
                    mp_render::store_gpu_error_for(
                        scope,
                        format!("uncaptured wgpu error: {error}"),
                    );
                }));
            scope
        })
        .unwrap_or(0);
    let format = manager
        .surface_texture_format()
        .ok_or_else(|| WebError::new("browser surface has no configured format"))?;
    let mut backend = manager
        .backend()
        .ok_or_else(|| WebError::new("browser backend unavailable after canvas initialization"))?;
    validate_baseline_3d(&backend, format, Pipeline3DConfig::default()).map_err(|error| {
        WebError::new(format!(
            "3D capabilities unsupported for format {format:?}: {error}"
        ))
    })?;
    let mut renderer2d = Renderer2D::new_async(&mut backend, format)
        .await
        .map_err(|error| WebError::new(format!("2D renderer initialization failed: {error}")))?;
    let renderer3d = Renderer3D::new_async(&mut backend, format)
        .await
        .map_err(|error| WebError::new(format!("3D renderer initialization failed: {error}")))?;
    let font = Font::load_from_source_async(&mut backend, source, font_path)
        .await
        .map_err(|error| WebError::new(format!("font load failed for {font_path:?}: {error}")))?;
    let font_slot = renderer2d
        .register_texture(&mut backend, font.texture.id)
        .map_err(|error| WebError::new(format!("font bind group failed: {error}")))?;
    if let Some(error) = mp_render::take_gpu_error_for(error_scope) {
        return Err(WebError::new(format!("gpu validation error: {error}")));
    }
    Ok(HybridResources {
        manager,
        renderer2d,
        renderer3d,
        font,
        font_slot,
        format,
        error_scope,
    })
}

/// Owns the browser canvas surface, 3D renderer, 2D renderer, and font.
pub(crate) struct HybridRenderHost {
    manager: RenderManager,
    renderer2d: Renderer2D,
    renderer3d: Renderer3D,
    font: Font,
    font_slot: u32,
    format: TextureFormat,
    backend: WebBackend,
    batch: QuadBatch,
    quads: Vec<QuadInstance>,
    error_scope: u64,
}

impl Drop for HybridRenderHost {
    fn drop(&mut self) {
        let _ = mp_render::take_gpu_error_for(self.error_scope);
    }
}

impl HybridRenderHost {
    pub(crate) async fn new(
        canvas: HtmlCanvasElement,
        width: u32,
        height: u32,
        backend: WebBackend,
        source: &dyn AssetSource,
        font_path: &str,
    ) -> Result<Self, WebError> {
        let resources = build_resources(canvas, width, height, backend, source, font_path).await?;
        Ok(Self {
            manager: resources.manager,
            renderer2d: resources.renderer2d,
            renderer3d: resources.renderer3d,
            font: resources.font,
            font_slot: resources.font_slot,
            format: resources.format,
            backend,
            batch: QuadBatch::with_capacity(HUD_CAPACITY),
            quads: Vec::with_capacity(HUD_CAPACITY),
            error_scope: resources.error_scope,
        })
    }

    pub(crate) fn active_backend(&self) -> &'static str {
        self.manager
            .gpu()
            .map(|gpu| crate::dom::backend_label(gpu.adapter.get_info().backend, self.backend))
            .unwrap_or_else(|| self.backend.as_str())
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        self.manager.resize(width, height);
    }

    /// Active device's 2D texture dimension limit clamped to `MAX_CANVAS_DIM`.
    pub(crate) fn max_texture_dimension_2d(&self) -> u32 {
        self.manager
            .gpu()
            .map(|gpu| gpu.device.limits().max_texture_dimension_2d)
            .unwrap_or(crate::host::MAX_CANVAS_DIM)
            .clamp(1, crate::host::MAX_CANVAS_DIM)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn render_frame<F>(
        &mut self,
        canvas: &HtmlCanvasElement,
        physical: [u32; 2],
        source: &dyn AssetSource,
        font_path: &str,
        delta_seconds: f32,
        frame_cb: &mut F,
    ) -> Result<bool, WebError>
    where
        F: for<'a> FnMut(&Hybrid3DView<'a>, &mut Vec<QuadInstance>) -> Hybrid3DFrame,
    {
        if let Some(error) = self.visible_failure() {
            return Err(error);
        }
        self.reconcile_format().await?;
        let (width, height) = self
            .manager
            .size()
            .unwrap_or((physical[0].max(1), physical[1].max(1)));
        let status = self.draw(width, height, delta_seconds, frame_cb);
        if let Some(error) = self.visible_failure() {
            return Err(error);
        }
        match status {
            FrameStatus::Presented => Ok(true),
            FrameStatus::Skipped | FrameStatus::Reconfigured => Ok(false),
            FrameStatus::FormatChanged(_) => {
                let target_format = self.manager.surface_texture_format().unwrap_or(self.format);
                self.rebuild_format(target_format).await?;
                Ok(false)
            }
            FrameStatus::Lost | FrameStatus::DeviceLost | FrameStatus::NoDevice => {
                self.rebuild_all(canvas, physical, source, font_path)
                    .await?;
                Ok(false)
            }
            FrameStatus::NoSurface => {
                let zero = physical[0] == 0 || physical[1] == 0;
                if self.manager.gpu().is_none() || !zero {
                    self.rebuild_all(canvas, physical, source, font_path)
                        .await?;
                }
                Ok(false)
            }
        }
    }

    async fn reconcile_format(&mut self) -> Result<(), WebError> {
        let Some(format) = self.manager.surface_texture_format() else {
            return Ok(());
        };
        if self.format != format
            || self.renderer2d.format() != format
            || self.renderer3d.format() != format
        {
            self.rebuild_format(format).await?;
        }
        Ok(())
    }

    async fn rebuild_format(&mut self, format: TextureFormat) -> Result<(), WebError> {
        let mut backend = self
            .manager
            .backend()
            .ok_or_else(|| WebError::new("browser backend unavailable for format rebuild"))?;
        validate_baseline_3d(&backend, format, Pipeline3DConfig::default()).map_err(|error| {
            WebError::new(format!(
                "3D capabilities unsupported for format {format:?}: {error}"
            ))
        })?;
        self.renderer2d
            .rebuild_for_format_async(&mut backend, format)
            .await
            .map_err(|error| WebError::new(format!("2D format rebuild failed: {error}")))?;
        self.renderer3d
            .rebuild_for_format_async(&mut backend, format)
            .await
            .map_err(|error| WebError::new(format!("3D format rebuild failed: {error}")))?;
        self.format = format;
        Ok(())
    }

    async fn rebuild_all(
        &mut self,
        canvas: &HtmlCanvasElement,
        physical: [u32; 2],
        source: &dyn AssetSource,
        font_path: &str,
    ) -> Result<(), WebError> {
        let resources = build_resources(
            canvas.clone(),
            physical[0],
            physical[1],
            self.backend,
            source,
            font_path,
        )
        .await?;
        let _ = mp_render::take_gpu_error_for(self.error_scope);
        self.manager = resources.manager;
        self.renderer2d = resources.renderer2d;
        self.renderer3d = resources.renderer3d;
        self.font = resources.font;
        self.font_slot = resources.font_slot;
        self.format = resources.format;
        self.error_scope = resources.error_scope;
        Ok(())
    }

    fn visible_failure(&self) -> Option<WebError> {
        if let Some(error) = mp_render::take_gpu_error_for(self.error_scope) {
            return Some(WebError::new(format!("gpu validation error: {error}")));
        }
        if let Some(format) = self.renderer3d.failed_format() {
            return Some(WebError::new(format!(
                "3D format {format:?} is unsupported by the browser host"
            )));
        }
        if self.renderer3d.depth_failed() {
            return Some(WebError::new(
                "3D depth target failed validation in the browser host",
            ));
        }
        if let Some(gpu) = self.manager.gpu()
            && gpu.take_depth_failed()
        {
            return Some(WebError::new(
                "3D depth failure reported by the browser GPU context",
            ));
        }
        None
    }

    fn draw<F>(
        &mut self,
        width: u32,
        height: u32,
        delta_seconds: f32,
        frame_cb: &mut F,
    ) -> FrameStatus
    where
        F: for<'a> FnMut(&Hybrid3DView<'a>, &mut Vec<QuadInstance>) -> Hybrid3DFrame,
    {
        self.quads.clear();
        let frame = {
            let view = Hybrid3DView {
                font: &self.font,
                font_slot: self.font_slot,
                width,
                height,
                delta_seconds,
            };
            frame_cb(&view, &mut self.quads)
        };
        self.batch.clear();
        self.batch.extend(self.quads.iter().copied());
        let clear_color = frame.clear_color;
        let camera = CameraView {
            x: width as f32 * 0.5,
            y: height as f32 * 0.5,
            zoom: 1.0,
            rotation_rad: 0.0,
        };
        let HybridRenderHost {
            manager,
            renderer2d,
            renderer3d,
            batch,
            ..
        } = self;
        let dispatch =
            crate::hybrid_plan::plan_hybrid_dispatch(frame.draw_list.as_ref().map(|dl| dl.len()));
        renderer3d.set_scene_uniform(frame.scene);
        if matches!(
            dispatch,
            crate::hybrid_plan::HybridDispatchPlan::SingleObject
        ) {
            renderer3d.set_object_uniform(frame.object);
        }
        manager.render_frame_with_clear(false, |ctx| {
            renderer3d.begin_frame();
            match dispatch {
                crate::hybrid_plan::HybridDispatchPlan::MultiObject(_) => {
                    if let Some(draw_list) = frame.draw_list.as_ref() {
                        renderer3d.draw_list(
                            ctx.backend,
                            ctx.cmd,
                            ctx.target,
                            width,
                            height,
                            mp_render::LoadOp::Clear(clear_color),
                            draw_list,
                        );
                    }
                }
                crate::hybrid_plan::HybridDispatchPlan::SingleObject => {
                    renderer3d.draw_frame(
                        ctx.backend,
                        ctx.cmd,
                        ctx.target,
                        width,
                        height,
                        mp_render::LoadOp::Clear(clear_color),
                    );
                }
                crate::hybrid_plan::HybridDispatchPlan::EmptyDrawList => {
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
                camera,
                None,
                batch,
            );
        })
    }
}
