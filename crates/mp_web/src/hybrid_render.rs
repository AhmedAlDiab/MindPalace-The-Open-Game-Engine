//! Async browser render host for the hybrid 3D scene and 2D HUD.

use mp_platform::AssetSource;
use mp_render::{FrameStatus, GpuBackend, RenderManager, TextureFormat};
use mp_render_2d::{Font, QuadBatch, QuadInstance, Renderer2D};
use mp_render_3d::{MaterialId, MeshSlice3D, Pipeline3DConfig, Renderer3D, validate_baseline_3d};
use web_sys::HtmlCanvasElement;

use crate::WebBackend;
use crate::error::WebError;
use crate::hybrid::{Hybrid3DFrame, Hybrid3DView};
use crate::hybrid_draw::draw_hybrid_frame;
use crate::hybrid_resources::build_resources;

const HUD_CAPACITY: usize = 256;

/// Owns the browser canvas surface, 3D renderer, 2D renderer, user state, and font.
pub(crate) struct HybridRenderHost<S> {
    manager: RenderManager,
    canvas: HtmlCanvasElement,
    renderer2d: Renderer2D,
    renderer3d: Renderer3D,
    default_mesh: MeshSlice3D,
    default_material: MaterialId,
    user_state: S,
    font: Font,
    font_slot: u32,
    format: TextureFormat,
    backend: WebBackend,
    batch: QuadBatch,
    quads: Vec<QuadInstance>,
    rebuilds: crate::rebuild_budget::RebuildBudget,
    error_scope: u64,
}

impl<S> Drop for HybridRenderHost<S> {
    fn drop(&mut self) {
        let _ = mp_render::take_gpu_error_for(self.error_scope);
    }
}

impl<S> HybridRenderHost<S> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn new<Setup>(
        canvas: HtmlCanvasElement,
        width: u32,
        height: u32,
        backend: WebBackend,
        source: &dyn AssetSource,
        font_path: &str,
        setup: &mut Setup,
    ) -> Result<Self, WebError>
    where
        Setup: FnMut(&mut dyn GpuBackend, &mut Renderer3D, &dyn AssetSource) -> Result<S, String>,
    {
        let resources =
            build_resources(canvas, width, height, backend, source, font_path, setup).await?;
        Ok(Self {
            manager: resources.manager,
            canvas: resources.canvas,
            renderer2d: resources.renderer2d,
            renderer3d: resources.renderer3d,
            default_mesh: resources.default_mesh,
            default_material: resources.default_material,
            user_state: resources.user_state,
            font: resources.font,
            font_slot: resources.font_slot,
            format: resources.format,
            backend,
            batch: QuadBatch::with_capacity(HUD_CAPACITY),
            quads: Vec::with_capacity(HUD_CAPACITY),
            rebuilds: crate::rebuild_budget::RebuildBudget::default(),
            error_scope: resources.error_scope,
        })
    }

    /// Active canvas element (updated if WebGL2 fallback replaced the DOM node).
    pub(crate) fn canvas(&self) -> &HtmlCanvasElement {
        &self.canvas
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
    pub(crate) async fn render_frame<Setup, F>(
        &mut self,
        canvas: &HtmlCanvasElement,
        physical: [u32; 2],
        source: &dyn AssetSource,
        font_path: &str,
        delta_seconds: f32,
        app: &mp_runtime::GameApp,
        setup: &mut Setup,
        frame_cb: &mut F,
    ) -> Result<bool, WebError>
    where
        Setup: FnMut(&mut dyn GpuBackend, &mut Renderer3D, &dyn AssetSource) -> Result<S, String>,
        F: for<'a> FnMut(&Hybrid3DView<'a>, &mut S, &mut Vec<QuadInstance>) -> Hybrid3DFrame,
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
            self.default_mesh,
            self.default_material,
            &mut self.user_state,
            &self.font,
            self.font_slot,
            &mut self.batch,
            &mut self.quads,
            width,
            height,
            delta_seconds,
            app,
            frame_cb,
        );
        if let Some(error) = self.visible_failure() {
            return Err(error);
        }
        match status {
            FrameStatus::Presented => {
                self.rebuilds.reset();
                Ok(true)
            }
            FrameStatus::Skipped | FrameStatus::Reconfigured => Ok(false),
            FrameStatus::FormatChanged(_) => {
                let target_format = self.manager.surface_texture_format().unwrap_or(self.format);
                self.rebuild_format(target_format).await?;
                Ok(false)
            }
            FrameStatus::Lost | FrameStatus::DeviceLost | FrameStatus::NoDevice => {
                self.rebuild_all(canvas, physical, source, font_path, setup)
                    .await?;
                Ok(false)
            }
            FrameStatus::NoSurface => {
                let zero = physical[0] == 0 || physical[1] == 0;
                if self.manager.gpu().is_none() || !zero {
                    self.rebuild_all(canvas, physical, source, font_path, setup)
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
        let active = self.active_backend();
        let mut backend = self.manager.backend().ok_or_else(|| {
            WebError::new(format!("{active} backend unavailable for format rebuild"))
        })?;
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

    async fn rebuild_all<Setup>(
        &mut self,
        canvas: &HtmlCanvasElement,
        physical: [u32; 2],
        source: &dyn AssetSource,
        font_path: &str,
        setup: &mut Setup,
    ) -> Result<(), WebError>
    where
        Setup: FnMut(&mut dyn GpuBackend, &mut Renderer3D, &dyn AssetSource) -> Result<S, String>,
    {
        self.rebuilds.record_rebuild()?;
        let resources = build_resources(
            canvas.clone(),
            physical[0],
            physical[1],
            self.backend,
            source,
            font_path,
            setup,
        )
        .await?;
        let _ = mp_render::take_gpu_error_for(self.error_scope);
        self.manager = resources.manager;
        self.canvas = resources.canvas;
        self.renderer2d = resources.renderer2d;
        self.renderer3d = resources.renderer3d;
        self.default_mesh = resources.default_mesh;
        self.default_material = resources.default_material;
        self.user_state = resources.user_state;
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
