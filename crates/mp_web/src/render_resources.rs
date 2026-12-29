//! Resource creation, format mapping, and command submission for the 2D web host.

use mp_render::{FrameStatus, RenderManager, TextureFormat, WgpuBackend};
use mp_render_2d::{CameraView, QuadBatch, Renderer2D, ViewportRect};
use mp_runtime::{GameApp, GamePlugin, RenderStage};
use web_sys::HtmlCanvasElement;

/// Boxed future returned by an async browser render-stage factory.
pub(crate) type AsyncStageFuture = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Option<Box<dyn RenderStage>>, String>>>,
>;

/// Factory invoked on startup, format rebuild, and device recovery to create a render stage.
pub(crate) type AsyncStageFactory = Box<dyn FnMut(WgpuBackend, TextureFormat) -> AsyncStageFuture>;

use crate::WebBackend;
use crate::WebError;
use crate::render_texture::{TextureCache, load_uploads};
use crate::ui_draw::draw_ui_passes;

/// Initialized WebGPU manager, 2D renderer, retained textures, and error scope.
pub(crate) struct Resources {
    pub(crate) manager: RenderManager,
    pub(crate) canvas: HtmlCanvasElement,
    pub(crate) renderer: Renderer2D,
    pub(crate) format: TextureFormat,
    pub(crate) textures: TextureCache,
    pub(crate) error_scope: u64,
}

/// Create the browser surface, 2D renderer, and initial retained texture uploads.
pub(crate) async fn build_resources(
    canvas: HtmlCanvasElement,
    width: u32,
    height: u32,
    app: &GameApp,
    backend: WebBackend,
) -> Result<Resources, WebError> {
    let (manager, canvas) =
        crate::backend_init::init_browser_manager(canvas, width, height, backend).await?;
    let active = manager
        .gpu()
        .map(|gpu| crate::dom::backend_label(gpu.adapter.get_info().backend, backend))
        .unwrap_or_else(|| backend.as_str());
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
        .ok_or_else(|| WebError::new(format!("{active} surface has no configured format")))?;
    let mut backend = manager.backend().ok_or_else(|| {
        WebError::new(format!(
            "{active} backend unavailable after canvas initialization"
        ))
    })?;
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
        canvas,
        renderer,
        format,
        textures,
        error_scope,
    })
}

/// Build the optional render stage via an explicit async factory or `GamePlugin::render_stage_async`.
pub(crate) async fn build_render_stage(
    manager: &RenderManager,
    format: TextureFormat,
    error_scope: u64,
    plugin: Option<&dyn GamePlugin>,
    stage_factory: Option<&mut AsyncStageFactory>,
) -> Result<Option<Box<dyn RenderStage>>, WebError> {
    let Some(mut backend) = manager.backend() else {
        return Ok(None);
    };
    let stage = if let Some(factory) = stage_factory {
        factory(backend, format).await.map_err(|error| {
            WebError::new(format!("render stage initialization failed: {error}"))
        })?
    } else if let Some(plugin) = plugin {
        plugin
            .render_stage_async(mp_render::AsyncBackend::Wgpu(&mut backend), format)
            .await
    } else {
        None
    };
    if let Some(error) = mp_render::take_gpu_error_for(error_scope) {
        return Err(WebError::new(format!("gpu validation error: {error}")));
    }
    Ok(stage)
}

/// Return any uncaptured GPU error or browser depth-target failure.
pub(crate) fn visible_failure(manager: &RenderManager, error_scope: u64) -> Option<WebError> {
    if let Some(error) = mp_render::take_gpu_error_for(error_scope) {
        return Some(WebError::new(format!("gpu validation error: {error}")));
    }
    if manager.gpu().is_some_and(|gpu| gpu.take_depth_failed()) {
        return Some(WebError::new(
            "depth target failure reported by the browser GPU context",
        ));
    }
    None
}

/// Convert a reported `wgpu::TextureFormat` into the engine's `TextureFormat`.
pub(crate) fn map_wgpu_format(
    format: mp_render::wgpu::TextureFormat,
    fallback: TextureFormat,
) -> TextureFormat {
    match format {
        mp_render::wgpu::TextureFormat::Rgba8UnormSrgb => TextureFormat::Rgba8UnormSrgb,
        mp_render::wgpu::TextureFormat::Bgra8UnormSrgb => TextureFormat::Bgra8UnormSrgb,
        mp_render::wgpu::TextureFormat::Rgba8Unorm => TextureFormat::Rgba8Unorm,
        mp_render::wgpu::TextureFormat::Bgra8Unorm => TextureFormat::Bgra8Unorm,
        mp_render::wgpu::TextureFormat::Rgba16Float => TextureFormat::Rgba16Float,
        mp_render::wgpu::TextureFormat::Rgb10a2Unorm => TextureFormat::Rgb10a2Unorm,
        _ => fallback,
    }
}

/// Record the optional custom render stage, 2D scene batch, and HUD passes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_present(
    manager: &mut RenderManager,
    renderer: &mut Renderer2D,
    render_stage: &mut Option<Box<dyn RenderStage>>,
    app_view: &GameApp,
    ui: Option<&mp_runtime::UiTree>,
    canvas: (u32, u32),
    target_size: (u32, u32),
    camera: CameraView,
    viewport: Option<ViewportRect>,
    insets: mp_platform::SafeAreaInsets,
    batch: &mut QuadBatch,
    ui_base: &mut QuadBatch,
    ui_scroll: &mut QuadBatch,
    ui_overlay: &mut QuadBatch,
) -> FrameStatus {
    let stage_clears = if let Some(stage) = render_stage.as_mut() {
        stage.prepare(app_view, target_size.0, target_size.1);
        stage.clears_color()
    } else {
        false
    };
    manager.render_frame_with_clear(!stage_clears, |ctx| {
        renderer.begin_frame();
        if let Some(stage) = render_stage.as_mut() {
            stage.draw(ctx);
        }
        renderer.record(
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
            app_view,
            ui,
            canvas,
            target_size,
            camera,
            viewport,
            insets,
            ctx.backend,
            ctx.cmd,
            ctx.target,
            renderer,
            first_instance,
            ui_base,
            ui_scroll,
            ui_overlay,
        );
    })
}
