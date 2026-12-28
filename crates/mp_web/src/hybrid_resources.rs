//! Async GPU/resource setup for the browser hybrid 3D render host.

use mp_platform::AssetSource;
use mp_render::{RenderManager, TextureFormat};
use mp_render_2d::{Font, Renderer2D};
use mp_render_3d::{Pipeline3DConfig, Renderer3D, validate_baseline_3d};
use web_sys::HtmlCanvasElement;

use crate::WebBackend;
use crate::error::WebError;

/// Initialized swapchain manager, 2D/3D renderers, HUD font, and error scope.
pub(crate) struct HybridResources {
    pub(crate) manager: RenderManager,
    pub(crate) renderer2d: Renderer2D,
    pub(crate) renderer3d: Renderer3D,
    pub(crate) font: Font,
    pub(crate) font_slot: u32,
    pub(crate) format: TextureFormat,
    pub(crate) error_scope: u64,
}

/// Initialize a browser surface, validate 3D capabilities, and load the HUD font.
pub(crate) async fn build_resources(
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
