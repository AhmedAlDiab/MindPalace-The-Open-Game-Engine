//! Async browser render host for the hybrid 3D scene and 2D HUD.

use mp_platform::AssetSource;
use mp_render::{FrameStatus, RenderManager, TextureFormat};
use mp_render_2d::{Font, QuadBatch, QuadInstance, Renderer2D};
use mp_render_3d::{Pipeline3DConfig, Renderer3D, validate_baseline_3d};
use web_sys::HtmlCanvasElement;

use crate::WebBackend;
use crate::error::WebError;
use crate::hybrid::{Hybrid3DFrame, Hybrid3DView};
use crate::hybrid_draw::draw_hybrid_frame;
use crate::hybrid_resources::build_resources;

const HUD_CAPACITY: usize = 256;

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
        let status = draw_hybrid_frame(
            &mut self.manager,
            &mut self.renderer2d,
            &mut self.renderer3d,
            &self.font,
            self.font_slot,
            &mut self.batch,
            &mut self.quads,
            width,
            height,
            delta_seconds,
            frame_cb,
        );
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
}
