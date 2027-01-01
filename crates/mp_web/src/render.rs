//! Async browser WebGPU render host for the 2D scene and HUD.

use mp_render::{FrameStatus, RenderManager, TextureFormat};
use mp_render_2d::{QuadBatch, QuadInstance, Renderer2D, fit_viewport};
use mp_runtime::{GameApp, GamePlugin, RenderStage};
use web_sys::HtmlCanvasElement;

use crate::WebBackend;
use crate::WebError;
use crate::render_resources::{
    AsyncStageFactory, build_render_stage, build_resources, map_wgpu_format, record_present,
    visible_failure,
};
use crate::render_texture::{TextureCache, load_uploads};

const SCENE_CAPACITY: usize = 4096;
const UI_CAPACITY: usize = 1024;

/// Owns the browser canvas surface, 2D renderer, retained textures, and HUD.
pub(crate) struct RenderHost {
    manager: RenderManager,
    canvas: HtmlCanvasElement,
    renderer: Renderer2D,
    format: TextureFormat,
    backend: WebBackend,
    render_stage: Option<Box<dyn RenderStage>>,
    render_stage_format: Option<TextureFormat>,
    stage_factory: Option<AsyncStageFactory>,
    textures: TextureCache,
    ui: Option<mp_runtime::UiTree>,
    batch: QuadBatch,
    quads: Vec<QuadInstance>,
    ui_base: QuadBatch,
    ui_scroll: QuadBatch,
    ui_overlay: QuadBatch,
    rebuilds: crate::rebuild_budget::RebuildBudget,
    error_scope: u64,
}

impl Drop for RenderHost {
    fn drop(&mut self) {
        let _ = mp_render::take_gpu_error_for(self.error_scope);
    }
}

impl RenderHost {
    /// Create a host, initialize its WebGPU canvas, and load all current uploads.
    pub(crate) async fn new(
        canvas: HtmlCanvasElement,
        width: u32,
        height: u32,
        app: &GameApp,
        backend: WebBackend,
        plugin: Option<&dyn GamePlugin>,
        mut stage_factory: Option<AsyncStageFactory>,
    ) -> Result<Self, WebError> {
        let res = build_resources(canvas, width, height, app, backend).await?;
        let render_stage = build_render_stage(
            &res.manager,
            res.format,
            res.error_scope,
            plugin,
            stage_factory.as_mut(),
        )
        .await?;
        let render_stage_format = render_stage.as_ref().map(|_| res.format);
        Ok(Self {
            manager: res.manager,
            canvas: res.canvas,
            renderer: res.renderer,
            format: res.format,
            backend,
            render_stage,
            render_stage_format,
            stage_factory,
            textures: res.textures,
            ui: None,
            batch: QuadBatch::with_capacity(SCENE_CAPACITY),
            quads: Vec::with_capacity(SCENE_CAPACITY),
            ui_base: QuadBatch::with_capacity(UI_CAPACITY),
            ui_scroll: QuadBatch::with_capacity(UI_CAPACITY),
            ui_overlay: QuadBatch::with_capacity(UI_CAPACITY),
            rebuilds: crate::rebuild_budget::RebuildBudget::default(),
            error_scope: res.error_scope,
        })
    }

    /// Active canvas element (updated if WebGL2 fallback replaced the DOM node).
    pub(crate) fn canvas(&self) -> &HtmlCanvasElement {
        &self.canvas
    }

    /// Active backend label reported in readiness telemetry.
    pub(crate) fn active_backend(&self) -> &'static str {
        self.manager
            .gpu()
            .map(|gpu| crate::dom::backend_label(gpu.adapter.get_info().backend, self.backend))
            .unwrap_or_else(|| self.backend.as_str())
    }

    /// Resize the swapchain; zero inputs clamp to one pixel inside `RenderManager`.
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

    /// Route a touch sample through the live HUD before forwarding to gameplay.
    pub(crate) fn route_touch(&mut self, app: &mut GameApp, touch: mp_runtime::TouchEvent) -> bool {
        app.sync_ui(&mut self.ui);
        let Some(ui) = &mut self.ui else {
            return false;
        };
        let (w, h) = app.canvas_size();
        ui.update([w as f32, h as f32], app.safe_area());
        ui.update_world_pins(app);
        ui.apply_touch(touch, app.ui_events_mut())
    }

    /// Advance HUD scroll/animation state by one fixed tick.
    pub(crate) fn step_ui(&mut self, dt: f32) {
        if let Some(ui) = &mut self.ui {
            ui.step(dt);
        }
    }

    /// Sync assets, draw the 2D scene and HUD, and handle presentation failures.
    /// Returns `Ok(true)` only when a frame was submitted and presented cleanly.
    pub(crate) async fn render_frame(
        &mut self,
        canvas: &HtmlCanvasElement,
        physical: [u32; 2],
        app: &mut GameApp,
        plugin: Option<&dyn GamePlugin>,
    ) -> Result<bool, WebError> {
        if let Some(error) = visible_failure(&self.manager, self.error_scope) {
            return Err(error);
        }
        self.reconcile_format(plugin).await?;
        self.sync_assets(app).await?;
        let status = self.present(app);
        if let Some(error) = visible_failure(&self.manager, self.error_scope) {
            return Err(error);
        }
        match status {
            FrameStatus::Presented => {
                self.rebuilds.reset();
                Ok(true)
            }
            FrameStatus::Skipped | FrameStatus::Reconfigured => Ok(false),
            FrameStatus::FormatChanged(format) => {
                let target_format = self
                    .manager
                    .surface_texture_format()
                    .unwrap_or_else(|| map_wgpu_format(format, self.format));
                self.rebuild_format(target_format, plugin).await?;
                Ok(false)
            }
            FrameStatus::Lost | FrameStatus::DeviceLost | FrameStatus::NoDevice => {
                self.rebuild(canvas, physical, app, plugin).await?;
                Ok(false)
            }
            FrameStatus::NoSurface => {
                let zero = physical[0] == 0 || physical[1] == 0;
                if self.manager.gpu().is_none() || !zero {
                    self.rebuild(canvas, physical, app, plugin).await?;
                }
                Ok(false)
            }
        }
    }

    async fn reconcile_format(&mut self, plugin: Option<&dyn GamePlugin>) -> Result<(), WebError> {
        if let Some(format) = self.manager.surface_texture_format()
            && format != self.format
        {
            self.rebuild_format(format, plugin).await?;
        }
        if self.renderer.format() != self.format {
            self.rebuild_format(self.format, plugin).await?;
        }
        Ok(())
    }

    async fn rebuild_format(
        &mut self,
        format: TextureFormat,
        plugin: Option<&dyn GamePlugin>,
    ) -> Result<(), WebError> {
        let active = self.active_backend();
        let mut backend = self.manager.backend().ok_or_else(|| {
            WebError::new(format!("{active} backend unavailable for format rebuild"))
        })?;
        self.renderer
            .rebuild_for_format_async(&mut backend, format)
            .await
            .map_err(|error| WebError::new(format!("2D format rebuild failed: {error}")))?;
        self.format = format;
        if self.render_stage_format != Some(format) {
            let stage = build_render_stage(
                &self.manager,
                format,
                self.error_scope,
                plugin,
                self.stage_factory.as_mut(),
            )
            .await?;
            self.render_stage_format = stage.as_ref().map(|_| format);
            self.render_stage = stage;
        }
        Ok(())
    }

    async fn sync_assets(&mut self, app: &GameApp) -> Result<(), WebError> {
        let active = self.active_backend();
        let mut backend = self.manager.backend().ok_or_else(|| {
            WebError::new(format!("{active} backend unavailable for texture upload"))
        })?;
        let textures =
            load_uploads(app, &mut backend, &mut self.renderer, Some(&self.textures)).await?;
        let old = std::mem::replace(&mut self.textures, textures);
        crate::render_texture::destroy_cache(old, &mut backend);
        Ok(())
    }

    async fn rebuild(
        &mut self,
        canvas: &HtmlCanvasElement,
        physical: [u32; 2],
        app: &GameApp,
        plugin: Option<&dyn GamePlugin>,
    ) -> Result<(), WebError> {
        self.rebuilds.record_rebuild()?;
        let res =
            build_resources(canvas.clone(), physical[0], physical[1], app, self.backend).await?;
        let stage_res = build_render_stage(
            &res.manager,
            res.format,
            res.error_scope,
            plugin,
            self.stage_factory.as_mut(),
        )
        .await?;
        let _ = mp_render::take_gpu_error_for(self.error_scope);
        self.manager = res.manager;
        self.canvas = res.canvas;
        self.renderer = res.renderer;
        self.format = res.format;
        self.render_stage = stage_res;
        self.render_stage_format = self.render_stage.as_ref().map(|_| self.format);
        self.textures = res.textures;
        self.error_scope = res.error_scope;
        self.quads.clear();
        self.batch.clear();
        self.ui_base.clear();
        self.ui_scroll.clear();
        self.ui_overlay.clear();
        Ok(())
    }

    fn present(&mut self, app: &mut GameApp) -> FrameStatus {
        let target = self.manager.size();
        app.set_surface_size(target.map(|(w, h)| [w, h]));
        let canvas = app.canvas_size();
        let insets = app.safe_area();
        app.present_ui(&mut self.ui);
        if let Some(ui) = &mut self.ui {
            ui.update([canvas.0 as f32, canvas.1 as f32], insets);
            ui.update_world_pins(app);
        }
        let camera = app.camera_view();
        let viewport =
            target.map(|(w, h)| fit_viewport(w, h, canvas.0 as f32 / canvas.1.max(1) as f32));
        self.manager.set_clear_color(app.clear_color());
        self.quads.clear();
        app.quads_into(&mut self.quads);
        self.batch.clear();
        self.batch.extend(self.quads.iter().copied());
        let size = target.unwrap_or((canvas.0.max(1), canvas.1.max(1)));
        let (ui_b, ui_s, ui_o) = (&mut self.ui_base, &mut self.ui_scroll, &mut self.ui_overlay);
        record_present(
            &mut self.manager,
            &mut self.renderer,
            &mut self.render_stage,
            app,
            self.ui.as_ref(),
            canvas,
            size,
            camera,
            viewport,
            insets,
            &mut self.batch,
            ui_b,
            ui_s,
            ui_o,
        )
    }
}
