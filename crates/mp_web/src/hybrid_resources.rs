//! Async GPU/resource setup for the browser hybrid 3D render host.

use mp_platform::AssetSource;
use mp_render::{GpuBackend, RenderManager, TextureFormat};
use mp_render_2d::{Font, Renderer2D};
use mp_render_3d::{MaterialId, MeshSlice3D, Pipeline3DConfig, Renderer3D, validate_baseline_3d};
use web_sys::HtmlCanvasElement;

use crate::WebBackend;
use crate::error::WebError;

/// Initialized swapchain manager, 2D/3D renderers, defaults, HUD font, and user state.
pub(crate) struct HybridResources<S> {
    pub(crate) manager: RenderManager,
    pub(crate) canvas: HtmlCanvasElement,
    pub(crate) renderer2d: Renderer2D,
    pub(crate) renderer3d: Renderer3D,
    pub(crate) default_mesh: MeshSlice3D,
    pub(crate) default_material: MaterialId,
    pub(crate) user_state: S,
    pub(crate) font: Font,
    pub(crate) font_slot: u32,
    pub(crate) format: TextureFormat,
    pub(crate) error_scope: u64,
}

/// Initialize a browser surface, validate 3D capabilities, load the HUD font,
/// and invoke the caller's resource setup hook.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn build_resources<S, Setup>(
    canvas: HtmlCanvasElement,
    width: u32,
    height: u32,
    backend: WebBackend,
    source: &dyn AssetSource,
    font_path: &str,
    setup: &mut Setup,
) -> Result<HybridResources<S>, WebError>
where
    Setup: FnMut(&mut dyn GpuBackend, &mut Renderer3D, &dyn AssetSource) -> Result<S, String>,
{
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
    validate_baseline_3d(&backend, format, Pipeline3DConfig::default()).map_err(|error| {
        WebError::new(format!(
            "3D capabilities unsupported for format {format:?}: {error}"
        ))
    })?;
    let mut renderer2d = Renderer2D::new_async(&mut backend, format)
        .await
        .map_err(|error| WebError::new(format!("2D renderer initialization failed: {error}")))?;
    let mut renderer3d = match Renderer3D::new_async(&mut backend, format).await {
        Ok(renderer) => renderer,
        Err(error) => {
            renderer2d.destroy(&mut backend);
            return Err(WebError::new(format!(
                "3D renderer initialization failed: {error}"
            )));
        }
    };
    let default_material = match renderer3d.default_material_id(&mut backend) {
        Ok(material) => material,
        Err(error) => {
            renderer3d.destroy(&mut backend);
            renderer2d.destroy(&mut backend);
            return Err(WebError::new(format!(
                "3D default material init failed: {error}"
            )));
        }
    };
    let default_mesh = renderer3d.mesh().slice();
    let user_state = match setup(&mut backend, &mut renderer3d, source) {
        Ok(state) => state,
        Err(error) => {
            renderer3d.destroy(&mut backend);
            renderer2d.destroy(&mut backend);
            return Err(WebError::new(format!("hybrid 3D setup failed: {error}")));
        }
    };
    let font = match Font::load_from_source_async(&mut backend, source, font_path).await {
        Ok(font) => font,
        Err(error) => {
            renderer3d.destroy(&mut backend);
            renderer2d.destroy(&mut backend);
            return Err(WebError::new(format!(
                "font load failed for {font_path:?}: {error}"
            )));
        }
    };
    let font_slot = match renderer2d.register_texture(&mut backend, font.texture.id) {
        Ok(slot) => slot,
        Err(error) => {
            font.texture.destroy(&mut backend);
            renderer3d.destroy(&mut backend);
            renderer2d.destroy(&mut backend);
            return Err(WebError::new(format!("font bind group failed: {error}")));
        }
    };
    if let Some(error) = mp_render::take_gpu_error_for(error_scope) {
        font.texture.destroy(&mut backend);
        renderer3d.destroy(&mut backend);
        renderer2d.destroy(&mut backend);
        return Err(WebError::new(format!("gpu validation error: {error}")));
    }
    Ok(HybridResources {
        manager,
        canvas,
        renderer2d,
        renderer3d,
        default_mesh,
        default_material,
        user_state,
        font,
        font_slot,
        format,
        error_scope,
    })
}
