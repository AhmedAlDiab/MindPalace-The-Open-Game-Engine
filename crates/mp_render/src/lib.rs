//! Lifecycle-proof `wgpu` surface management.
//!
//! The important guarantee for M0 is that the GPU device outlives every
//! window. Android may destroy and recreate the `Surface` any number of times
//! while the process stays alive (lock screen, rotation, split screen...).
//! Recreating the device each time would be slow and, on some drivers, leak
//! driver state. Instead:
//!
//! * the [`wgpu::Instance`] is created once;
//! * the [`GpuContext`] (adapter + device + queue) is created lazily on the
//!   first `InitWindow`, with `compatible_surface: Some(&surface)` so mobile
//!   GLES/Vulkan adapters are selected correctly;
//! * the surface and its configuration live in [`SurfaceState`], which is
//!   dropped on `TerminateWindow` and rebuilt on the next `InitWindow`;
//! * capabilities are re-queried every time the surface is rebuilt, because a
//!   new native window can report different formats/present modes.
//!
//! Frame acquisition uses the `wgpu 31` [`wgpu::CurrentSurfaceTexture`] API:
//! there is no `SurfaceError` to match any more. `Timeout`/`Occluded` are
//! expected and mean "skip this frame"; `Outdated` is repaired in place;
//! `Lost` is reported to the caller, which owns the native window and can
//! rebuild the surface.

use std::fmt;

use mp_core::Color;
use wgpu::rwh::{HasDisplayHandle, HasWindowHandle};

pub mod headless;
pub mod quad;
pub mod sdf;

pub use headless::HeadlessRenderer;
pub use quad::{QUAD_FLAG_MSDF_TEXT, QUAD_FLAG_SDF, QUAD_FLAG_SPRITE, QuadInstance};
pub use sdf::{
    CameraView, DEFAULT_SDF_SHADER, SdfPipeline, ViewportRect, fit_viewport, phone_viewport,
};

/// Why the renderer could not be initialised.
#[derive(Debug)]
pub enum RenderError {
    SurfaceCreation(String),
    AdapterRequest(String),
    DeviceRequest(String),
    NoCompatibleFormat,
    Shader(String),
    Readback(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::SurfaceCreation(error) => write!(f, "surface creation failed: {error}"),
            RenderError::AdapterRequest(error) => write!(f, "adapter request failed: {error}"),
            RenderError::DeviceRequest(error) => write!(f, "device request failed: {error}"),
            RenderError::NoCompatibleFormat => {
                f.write_str("surface reports no compatible texture format")
            }
            RenderError::Shader(error) => write!(f, "shader validation failed: {error}"),
            RenderError::Readback(error) => write!(f, "readback failed: {error}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Outcome of asking the surface for a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameStatus {
    /// A frame was rendered and presented.
    Presented,
    /// Nothing to draw this time (timeout, occluded, validation error).
    Skipped,
    /// The swapchain was outdated and has been reconfigured; try again later.
    Reconfigured,
    /// The native surface is gone. The caller must rebuild it from the window.
    Lost,
    /// No surface is currently attached (e.g. paused).
    NoSurface,
    /// No device exists yet (no `InitWindow` has succeeded).
    NoDevice,
}

/// Adapter, device and queue. Kept alive across surface teardown.
pub struct GpuContext {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// A configured window surface.
pub struct SurfaceState {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
}

/// Placeholder cache keyed by the surface's texture format.
///
/// M1 will store the `QuadInstance` pipeline (vertex instance buffer +
/// `@builtin(vertex_index)` for GLES3) per format. M0 only needs the clear pass,
/// but the cache already exists so a format change on surface recreation can
/// invalidate it deterministically.
#[derive(Clone, Debug, Default)]
pub struct PipelineCache {
    formats: Vec<wgpu::TextureFormat>,
}

impl PipelineCache {
    pub fn contains(&self, format: wgpu::TextureFormat) -> bool {
        self.formats.contains(&format)
    }

    pub fn register(&mut self, format: wgpu::TextureFormat) {
        if !self.contains(format) {
            self.formats.push(format);
        }
    }

    pub fn clear(&mut self) {
        self.formats.clear();
    }

    pub fn formats(&self) -> &[wgpu::TextureFormat] {
        &self.formats
    }
}

/// Owns the GPU lifetime and the current surface.
pub struct RenderManager {
    instance: wgpu::Instance,
    gpu: Option<GpuContext>,
    surface: Option<SurfaceState>,
    pipelines: PipelineCache,
    clear_color: Color,
    sdf: Option<SdfPipeline>,
    sdf_format: Option<wgpu::TextureFormat>,
    sdf_shader: Option<String>,
    camera: CameraView,
    canvas_size: (u32, u32),
    viewport: Option<ViewportRect>,
}

impl RenderManager {
    /// Create the instance eagerly; the device is created on the first surface.
    pub fn new() -> Self {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        Self {
            instance,
            gpu: None,
            surface: None,
            pipelines: PipelineCache::default(),
            clear_color: Color::new(0.03, 0.03, 0.05, 1.0),
            sdf: None,
            sdf_format: None,
            sdf_shader: None,
            camera: CameraView::default(),
            canvas_size: (1, 1),
            viewport: None,
        }
    }

    /// Create or replace the surface for `window`.
    ///
    /// Both handle traits are required: unless the caller (or the instance)
    /// supplies a display handle, `wgpu` refuses to create the surface with
    /// `MissingDisplayHandle`. Desktop window objects implement both; Android
    /// pairs `ANativeWindow` with the zero-sized `AndroidDisplayHandle`.
    ///
    /// `width`/`height` are physical pixels. Zero values are clamped to one so
    /// a transiently empty content rect cannot panic `Surface::configure`.
    pub fn init_surface<W>(&mut self, window: W, width: u32, height: u32) -> Result<(), RenderError>
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        // Drop any stale surface first; this also drops the swapchain.
        self.surface = None;

        let target = wgpu::SurfaceTarget::from(window);
        let surface = self
            .instance
            .create_surface(target)
            .map_err(|error| RenderError::SurfaceCreation(format!("{error:?}")))?;

        if self.gpu.is_none() {
            self.gpu = Some(create_gpu(&self.instance, &surface)?);
        }

        let gpu = self.gpu.as_ref().expect("gpu initialised above");
        let config = configure_surface(&surface, gpu, width, height)?;

        self.pipelines.register(config.format);
        self.rebuild_sdf(config.format);
        log::info!(
            "surface initialised {}x{} format={:?}",
            config.width,
            config.height,
            config.format
        );
        self.surface = Some(SurfaceState { surface, config });
        Ok(())
    }

    /// (Re)create the SDF pipeline for `format`, or leave it disabled if the
    /// shader does not validate. Called on every surface creation because a
    /// foldable or HDR panel can switch the swapchain format.
    fn rebuild_sdf(&mut self, format: wgpu::TextureFormat) {
        let Some(gpu) = self.gpu.as_ref() else {
            self.sdf = None;
            self.sdf_format = None;
            return;
        };
        let source = self
            .sdf_shader
            .clone()
            .unwrap_or_else(|| DEFAULT_SDF_SHADER.to_owned());
        match SdfPipeline::new(&gpu.device, format, &source) {
            Ok(pipeline) => {
                self.sdf = Some(pipeline);
                self.sdf_format = Some(format);
            }
            Err(error) => {
                log::error!("SDF pipeline creation failed: {error}");
                self.sdf = None;
                self.sdf_format = None;
            }
        }
    }

    /// Replace the SDF shader. Invalid WGSL is rejected and the previous
    /// pipeline is kept, which is what hot reload needs.
    pub fn set_sdf_shader(&mut self, source: Option<&str>) -> bool {
        let previous = self.sdf_shader.clone();
        self.sdf_shader = source.map(str::to_owned);
        let Some(format) = self.sdf_format else {
            return true;
        };
        let candidate = self
            .sdf_shader
            .clone()
            .unwrap_or_else(|| DEFAULT_SDF_SHADER.to_owned());
        let created = match self.gpu.as_ref() {
            Some(gpu) => SdfPipeline::new(&gpu.device, format, &candidate),
            None => return true,
        };
        match created {
            Ok(pipeline) => {
                self.sdf = Some(pipeline);
                true
            }
            Err(error) => {
                log::error!("SDF shader rejected: {error}");
                self.sdf_shader = previous;
                false
            }
        }
    }

    pub fn set_camera(&mut self, camera: CameraView) {
        self.camera = camera;
    }

    /// Logical canvas size used by the SDF vertex shader.
    pub fn set_canvas_size(&mut self, width: u32, height: u32) {
        self.canvas_size = (width.max(1), height.max(1));
    }

    /// `None` renders across the whole target. `Some(rect)` is used by
    /// `mp preview --phone-frame` to letterbox a 9:20 content area.
    pub fn set_viewport(&mut self, viewport: Option<ViewportRect>) {
        self.viewport = viewport;
    }

    /// Forget the surface but keep the device alive.
    pub fn terminate_surface(&mut self) {
        if self.surface.take().is_some() {
            log::info!("surface terminated; device retained");
        }
    }

    /// Re-query capabilities and reconfigure the existing surface.
    pub fn reconfigure(&mut self) {
        let Some(surface_state) = self.surface.as_mut() else {
            return;
        };
        let Some(gpu) = self.gpu.as_ref() else {
            return;
        };
        let width = surface_state.config.width;
        let height = surface_state.config.height;
        match configure_surface(&surface_state.surface, gpu, width, height) {
            Ok(config) => {
                self.pipelines.register(config.format);
                surface_state.config = config;
                log::debug!("surface reconfigured {width}x{height}");
            }
            Err(error) => log::error!("surface reconfigure failed: {error}"),
        }
    }

    /// Resize the swapchain. No-op when the size is unchanged or no surface is
    /// attached.
    pub fn resize(&mut self, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        let Some(surface_state) = self.surface.as_mut() else {
            return;
        };
        if surface_state.config.width == width && surface_state.config.height == height {
            return;
        }
        let Some(gpu) = self.gpu.as_ref() else {
            return;
        };
        let mut config = surface_state.config.clone();
        config.width = width;
        config.height = height;
        surface_state.surface.configure(&gpu.device, &config);
        surface_state.config = config;
        log::debug!("surface resized {width}x{height}");
    }

    /// Set the colour used by the clear pass.
    pub fn set_clear_color(&mut self, color: Color) {
        self.clear_color = color;
    }

    pub fn clear_color(&self) -> Color {
        self.clear_color
    }

    /// Acquire, clear and present one frame with no instances (M0 path).
    pub fn render_frame(&mut self) -> FrameStatus {
        self.render_frame_with(&[])
    }

    /// Acquire, clear, draw the SDF instance batch and present one frame.
    pub fn render_frame_with(&mut self, instances: &[QuadInstance]) -> FrameStatus {
        let acquisition = match self.surface.as_ref() {
            Some(surface_state) => surface_state.surface.get_current_texture(),
            None => return FrameStatus::NoSurface,
        };

        let frame = match acquisition {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Timeout => return FrameStatus::Skipped,
            wgpu::CurrentSurfaceTexture::Occluded => return FrameStatus::Skipped,
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.reconfigure();
                return FrameStatus::Reconfigured;
            }
            wgpu::CurrentSurfaceTexture::Lost => return FrameStatus::Lost,
            wgpu::CurrentSurfaceTexture::Validation => {
                log::error!("surface validation error while acquiring frame");
                return FrameStatus::Skipped;
            }
        };

        let Some(gpu) = self.gpu.as_ref() else {
            return FrameStatus::NoDevice;
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mp-frame-encoder"),
            });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mp-clear-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(to_wgpu_color(self.clear_color)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        if let Some(sdf) = self.sdf.as_ref() {
            sdf.render(
                &gpu.device,
                &gpu.queue,
                &mut encoder,
                &view,
                instances,
                self.canvas_size,
                self.camera,
                self.viewport,
            );
        }

        gpu.queue.submit(Some(encoder.finish()));
        // Non-blocking poll: drives callbacks without stalling the frame.
        if let Err(error) = gpu.device.poll(wgpu::PollType::Poll) {
            log::warn!("device poll failed: {error}");
        }
        gpu.queue.present(frame);
        FrameStatus::Presented
    }

    pub fn gpu(&self) -> Option<&GpuContext> {
        self.gpu.as_ref()
    }

    pub fn surface_format(&self) -> Option<wgpu::TextureFormat> {
        self.surface.as_ref().map(|state| state.config.format)
    }

    pub fn size(&self) -> Option<(u32, u32)> {
        self.surface
            .as_ref()
            .map(|state| (state.config.width, state.config.height))
    }

    pub fn has_surface(&self) -> bool {
        self.surface.is_some()
    }

    pub fn pipelines(&self) -> &PipelineCache {
        &self.pipelines
    }
}

impl Default for RenderManager {
    fn default() -> Self {
        Self::new()
    }
}

fn create_gpu(
    instance: &wgpu::Instance,
    surface: &wgpu::Surface<'_>,
) -> Result<GpuContext, RenderError> {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: Some(surface),
        apply_limit_buckets: false,
    }))
    .map_err(|error| RenderError::AdapterRequest(format!("{error:?}")))?;

    // Guard rail: do not ask for desktop-class limits on mobile GLES. Start
    // from the WebGL2 downlevel set and only adopt the swapchain resolution.
    let required_limits =
        wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("MindPalace"),
        required_features: wgpu::Features::empty(),
        required_limits,
        ..Default::default()
    }))
    .map_err(|error| RenderError::DeviceRequest(format!("{error:?}")))?;

    let info = adapter.get_info();
    log::info!(
        "gpu adapter: {} ({:?}, {:?})",
        info.name,
        info.backend,
        info.device_type
    );

    Ok(GpuContext {
        adapter,
        device,
        queue,
    })
}

fn configure_surface(
    surface: &wgpu::Surface<'_>,
    gpu: &GpuContext,
    width: u32,
    height: u32,
) -> Result<wgpu::SurfaceConfiguration, RenderError> {
    // Capabilities must be re-queried: a new native window can support a
    // different set of formats/present modes than the old one.
    let capabilities = surface.get_capabilities(&gpu.adapter);
    let format = choose_format(&capabilities).ok_or(RenderError::NoCompatibleFormat)?;
    let present_mode = capabilities
        .present_modes
        .iter()
        .copied()
        .find(|mode| *mode == wgpu::PresentMode::Fifo)
        .unwrap_or(wgpu::PresentMode::Fifo);
    let alpha_mode = capabilities
        .alpha_modes
        .first()
        .copied()
        .unwrap_or(wgpu::CompositeAlphaMode::Opaque);

    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: width.max(1),
        height: height.max(1),
        present_mode,
        alpha_mode,
        view_formats: Vec::new(),
        desired_maximum_frame_latency: 2,
    };
    surface.configure(&gpu.device, &config);
    Ok(config)
}

fn choose_format(capabilities: &wgpu::SurfaceCapabilities) -> Option<wgpu::TextureFormat> {
    // Prefer an sRGB surface so shader output matches authored colours. Fall
    // back to the driver's preferred format otherwise.
    capabilities
        .formats
        .iter()
        .copied()
        .find(|format| is_srgb(*format))
        .or_else(|| capabilities.formats.first().copied())
}

fn is_srgb(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb
    )
}

fn to_wgpu_color(color: Color) -> wgpu::Color {
    wgpu::Color {
        r: f64::from(color.r),
        g: f64::from(color.g),
        b: f64::from(color.b),
        a: f64::from(color.a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_manager_starts_without_surface_or_device() {
        let mut manager = RenderManager::new();
        assert!(!manager.has_surface());
        assert!(manager.gpu().is_none());
        assert_eq!(manager.size(), None);
        assert_eq!(manager.render_frame(), FrameStatus::NoSurface);
    }

    #[test]
    fn srgb_formats_are_detected() {
        assert!(is_srgb(wgpu::TextureFormat::Rgba8UnormSrgb));
        assert!(is_srgb(wgpu::TextureFormat::Bgra8UnormSrgb));
        assert!(!is_srgb(wgpu::TextureFormat::Rgba8Unorm));
    }

    #[test]
    fn pipeline_cache_is_format_keyed() {
        let mut cache = PipelineCache::default();
        assert!(!cache.contains(wgpu::TextureFormat::Bgra8UnormSrgb));
        cache.register(wgpu::TextureFormat::Bgra8UnormSrgb);
        cache.register(wgpu::TextureFormat::Bgra8UnormSrgb);
        assert!(cache.contains(wgpu::TextureFormat::Bgra8UnormSrgb));
        assert_eq!(cache.formats().len(), 1);
        cache.clear();
        assert!(cache.formats().is_empty());
    }
}
