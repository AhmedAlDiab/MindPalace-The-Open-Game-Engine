//! Async browser WebGPU render host for the 2D scene and HUD.

use mp_render::{CommandList, FrameStatus, RenderManager, RenderTargetRef, TextureFormat};
use mp_render_2d::{QuadBatch, QuadInstance, Renderer2D, fit_viewport};
use mp_runtime::{GameApp, GamePlugin, RenderStage};
use web_sys::HtmlCanvasElement;

use crate::WebBackend;
use crate::WebError;
use crate::render_texture::{TextureCache, load_uploads};
use crate::ui_draw::draw_ui_passes;

const SCENE_CAPACITY: usize = 4096;
const UI_CAPACITY: usize = 1024;

/// Owns the browser canvas surface, 2D renderer, retained textures, and HUD.
pub(crate) struct RenderHost {
    manager: RenderManager,
    renderer: Renderer2D,
    format: TextureFormat,
    backend: WebBackend,
    render_stage: Option<Box<dyn RenderStage>>,
    render_stage_format: Option<TextureFormat>,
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

struct Resources {
    manager: RenderManager,
    renderer: Renderer2D,
    format: TextureFormat,
    textures: TextureCache,
    error_scope: u64,
}

async fn build_resources(
    canvas: HtmlCanvasElement,
    width: u32,
    height: u32,
    app: &GameApp,
    backend: WebBackend,
) -> Result<Resources, WebError> {
    let mut manager = RenderManager::new_browser(backend.into()).await;
    manager
        .init_canvas(canvas, width, height)
        .await
        .map_err(|error| {
            WebError::new(format!(
                "webgpu canvas initialization failed for backend {}: {error}",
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
        .ok_or_else(|| WebError::new("webgpu surface has no configured format"))?;
    let mut backend = manager
        .backend()
        .ok_or_else(|| WebError::new("webgpu backend unavailable after canvas initialization"))?;
    let mut renderer = Renderer2D::new_async(&mut backend, format)
        .await
        .map_err(|error| WebError::new(format!("2D renderer initialization failed: {error}")))?;
    let textures = match load_uploads(app, &mut backend, &mut renderer, None).await {
        Ok(textures) => textures,
        Err(error) => {
            renderer.destroy(&mut backend);
            return Err(error);
        }
    };
    if let Some(error) = mp_render::take_gpu_error_for(error_scope) {
        crate::render_texture::destroy_cache(textures, &mut backend);
        renderer.destroy(&mut backend);
        return Err(WebError::new(format!("gpu validation error: {error}")));
    }
    Ok(Resources {
        manager,
        renderer,
        format,
        textures,
        error_scope,
    })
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
    ) -> Result<Self, WebError> {
        let mut resources = build_resources(canvas, width, height, app, backend).await?;
        let render_stage = plugin.and_then(|p| {
            let mut gpu = resources.manager.backend()?;
            p.render_stage(&mut gpu, resources.format)
        });
        let render_stage_format = render_stage.as_ref().map(|_| resources.format);
        Ok(Self {
            manager: resources.manager,
            renderer: resources.renderer,
            format: resources.format,
            backend,
            render_stage,
            render_stage_format,
            textures: resources.textures,
            ui: None,
            batch: QuadBatch::with_capacity(SCENE_CAPACITY),
            quads: Vec::with_capacity(SCENE_CAPACITY),
            ui_base: QuadBatch::with_capacity(UI_CAPACITY),
            ui_scroll: QuadBatch::with_capacity(UI_CAPACITY),
            ui_overlay: QuadBatch::with_capacity(UI_CAPACITY),
            rebuilds: crate::rebuild_budget::RebuildBudget::default(),
            error_scope: resources.error_scope,
        })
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
        if let Some(ui) = &mut self.ui {
            let (w, h) = app.canvas_size();
            ui.update([w as f32, h as f32], app.safe_area());
            ui.update_world_pins(app);
            return ui.apply_touch(touch, app.ui_events_mut());
        }
        false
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
        if let Some(error) = mp_render::take_gpu_error_for(self.error_scope) {
            return Err(WebError::new(format!("gpu validation error: {error}")));
        }
        self.reconcile_format(plugin).await?;
        self.sync_assets(app).await?;
        let status = self.present(app);
        if let Some(error) = mp_render::take_gpu_error_for(self.error_scope) {
            return Err(WebError::new(format!("gpu validation error: {error}")));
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
                    .unwrap_or(match format {
                        mp_render::wgpu::TextureFormat::Rgba8UnormSrgb => {
                            TextureFormat::Rgba8UnormSrgb
                        }
                        mp_render::wgpu::TextureFormat::Bgra8UnormSrgb => {
                            TextureFormat::Bgra8UnormSrgb
                        }
                        mp_render::wgpu::TextureFormat::Rgba8Unorm => TextureFormat::Rgba8Unorm,
                        mp_render::wgpu::TextureFormat::Bgra8Unorm => TextureFormat::Bgra8Unorm,
                        mp_render::wgpu::TextureFormat::Rgba16Float => TextureFormat::Rgba16Float,
                        mp_render::wgpu::TextureFormat::Rgb10a2Unorm => TextureFormat::Rgb10a2Unorm,
                        _ => self.format,
                    });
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
        let mut backend = self
            .manager
            .backend()
            .ok_or_else(|| WebError::new("webgpu backend unavailable for format rebuild"))?;
        self.renderer
            .rebuild_for_format_async(&mut backend, format)
            .await
            .map_err(|error| WebError::new(format!("2D format rebuild failed: {error}")))?;
        self.format = format;
        if self.render_stage_format != Some(format) {
            self.render_stage = plugin.and_then(|p| p.render_stage(&mut backend, format));
            self.render_stage_format = self.render_stage.as_ref().map(|_| format);
        }
        Ok(())
    }

    async fn sync_assets(&mut self, app: &GameApp) -> Result<(), WebError> {
        let mut backend = self
            .manager
            .backend()
            .ok_or_else(|| WebError::new("webgpu backend unavailable for texture upload"))?;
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
        let resources =
            build_resources(canvas.clone(), physical[0], physical[1], app, self.backend).await?;
        let _ = mp_render::take_gpu_error_for(self.error_scope);
        self.manager = resources.manager;
        self.renderer = resources.renderer;
        self.format = resources.format;
        self.render_stage = plugin.and_then(|p| {
            let mut backend = self.manager.backend()?;
            p.render_stage(&mut backend, self.format)
        });
        self.render_stage_format = self.render_stage.as_ref().map(|_| self.format);
        self.textures = resources.textures;
        self.error_scope = resources.error_scope;
        Ok(())
    }

    fn present(&mut self, app: &mut GameApp) -> FrameStatus {
        let target = self.manager.size();
        app.set_surface_size(target.map(|(width, height)| [width, height]));
        let canvas = app.canvas_size();
        let canvas_f = [canvas.0 as f32, canvas.1 as f32];
        let insets = app.safe_area();
        app.present_ui(&mut self.ui);
        if let Some(ui) = &mut self.ui {
            ui.update(canvas_f, insets);
            ui.update_world_pins(app);
        }
        let camera = app.camera_view();
        let viewport = target.map(|(width, height)| {
            fit_viewport(width, height, canvas.0 as f32 / canvas.1.max(1) as f32)
        });
        self.manager.set_clear_color(app.clear_color());
        app.quads_into(&mut self.quads);
        self.batch.clear();
        self.batch.extend(self.quads.iter().copied());

        let RenderHost {
            manager,
            renderer,
            render_stage,
            ui,
            batch,
            ui_base,
            ui_scroll,
            ui_overlay,
            ..
        } = self;
        let Some(mut backend) = manager.backend() else {
            return FrameStatus::NoDevice;
        };
        let target_size = target.unwrap_or((canvas.0.max(1), canvas.1.max(1)));
        let app_view: &GameApp = app;
        let mut cmd = CommandList::new();
        renderer.begin_frame();
        if let Some(stage) = render_stage.as_mut() {
            stage.render(
                app_view,
                &mut backend,
                &mut cmd,
                RenderTargetRef::Surface,
                target_size.0,
                target_size.1,
            );
        } else {
            cmd.clear_target(
                "mp-web-clear",
                RenderTargetRef::Surface,
                app_view.clear_color(),
            );
        }
        renderer.record(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            canvas,
            camera,
            viewport,
            batch,
        );
        let first_instance = batch.len() as u32;
        draw_ui_passes(
            app_view,
            ui.as_ref(),
            canvas,
            target_size,
            camera,
            viewport,
            insets,
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            renderer,
            first_instance,
            ui_base,
            ui_scroll,
            ui_overlay,
        );
        manager.render_command_list(&cmd)
    }
}
