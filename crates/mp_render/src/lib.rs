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
//! This crate is deliberately **only** device/surface/lifecycle. The 2D quad
//! pipeline, atlases, fonts and UI live in `mp_render_2d`, which composes on
//! top through [`RenderManager::render_frame_with`]. That keeps the Android
//! dependency graph free of host-only tooling and lets M0 keep using the
//! clear-only [`RenderManager::render_frame`].
//!
//! Frame acquisition uses the `wgpu 31` [`wgpu::CurrentSurfaceTexture`] API:
//! there is no `SurfaceError` to match any more. `Timeout`/`Occluded` are
//! expected and mean "skip this frame"; `Outdated` is repaired in place;
//! `Lost` is reported to the caller, which owns the native window and can
//! rebuild the surface. `DeviceLost` also requires rebuilding the device and
//! all resources created on it.
//!
//! Primary types: [`GpuContext`], [`RenderManager`], [`RenderPipeline`],
//! [`FrameContext`], [`FrameStatus`], and [`GpuBackend`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub use mp_core::Color;
pub use wgpu;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use wgpu::rwh::{HasDisplayHandle, HasWindowHandle};

/// Why the renderer could not be initialised.
#[derive(Debug)]
pub enum RenderError {
    /// Surface creation variant.
    SurfaceCreation(String),
    /// Adapter request variant.
    AdapterRequest(String),
    /// Device request variant.
    DeviceRequest(String),
    /// Backend unavailable variant.
    BackendUnavailable(String),
    /// No compatible format variant.
    NoCompatibleFormat,
    /// Shader variant.
    Shader(String),
    /// Readback variant.
    Readback(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::SurfaceCreation(error) => write!(f, "surface creation failed: {error}"),
            RenderError::AdapterRequest(error) => write!(f, "adapter request failed: {error}"),
            RenderError::DeviceRequest(error) => write!(f, "device request failed: {error}"),
            RenderError::BackendUnavailable(error) => {
                write!(f, "browser backend unavailable: {error}")
            }
            RenderError::NoCompatibleFormat => {
                f.write_str("surface reports no compatible texture format")
            }
            RenderError::Shader(error) => write!(f, "shader validation failed: {error}"),
            RenderError::Readback(error) => write!(f, "readback failed: {error}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Requested browser rendering backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserBackend {
    /// Prefer WebGPU when detected, otherwise fall back to WebGL2.
    #[default]
    Auto,
    /// Require a WebGPU adapter.
    WebGpu,
    /// Require a WebGL2/GL adapter.
    WebGl2,
}

impl BrowserBackend {
    /// Borrow as string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::WebGpu => "webgpu",
            Self::WebGl2 => "webgl2",
        }
    }
}

impl fmt::Display for BrowserBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether an acquired adapter backend satisfies the requested browser backend policy.
#[allow(dead_code)]
pub(crate) fn browser_backend_matches(requested: BrowserBackend, actual: wgpu::Backend) -> bool {
    match requested {
        BrowserBackend::Auto => matches!(actual, wgpu::Backend::BrowserWebGpu | wgpu::Backend::Gl),
        BrowserBackend::WebGpu => actual == wgpu::Backend::BrowserWebGpu,
        BrowserBackend::WebGl2 => actual == wgpu::Backend::Gl,
    }
}

/// Whether a failed WebGPU initialization should retry with WebGL2 on an untouched canvas.
#[allow(dead_code)]
pub(crate) fn should_fallback_to_webgl2(requested: BrowserBackend, attempted_webgpu: bool) -> bool {
    requested == BrowserBackend::Auto && attempted_webgpu
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReconfigureOutcome {
    Unchanged,
    FormatChanged(wgpu::TextureFormat),
    DeviceLost,
    Failed,
}

fn map_reconfigure_outcome(outcome: ReconfigureOutcome) -> FrameStatus {
    match outcome {
        ReconfigureOutcome::Unchanged => FrameStatus::Reconfigured,
        ReconfigureOutcome::FormatChanged(format) => FrameStatus::FormatChanged(format),
        ReconfigureOutcome::DeviceLost => FrameStatus::DeviceLost,
        ReconfigureOutcome::Failed => FrameStatus::Lost,
    }
}

/// Outcome of asking the surface for a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameStatus {
    /// A frame was rendered and presented.
    Presented,
    /// Nothing to draw this time (timeout, occluded, validation error).
    Skipped,
    /// The swapchain was outdated and has been reconfigured; try again later.
    Reconfigured,
    /// Rebuild format-dependent pipelines before drawing the next frame.
    FormatChanged(wgpu::TextureFormat),
    /// The native surface is gone. The caller must rebuild it from the window.
    Lost,
    /// The GPU device is lost. Rebuild it, the surface, and device resources.
    DeviceLost,
    /// No surface is currently attached (e.g. paused).
    NoSurface,
    /// No device exists yet (no `InitWindow` has succeeded).
    NoDevice,
}

/// Adapter, device and queue. Kept alive across surface teardown.
#[derive(Clone)]
pub struct GpuContext {
    /// Adapter.
    pub adapter: wgpu::Adapter,
    /// Device.
    pub device: wgpu::Device,
    /// Queue.
    pub queue: wgpu::Queue,
    device_id: std::num::NonZeroU32,
    device_lost: Arc<AtomicBool>,
    depth_failed: Arc<AtomicBool>,
}

impl GpuContext {
    /// Request an adapter and device.
    ///
    /// `compatible_surface` is `Some` for windowed rendering and `None` for
    /// offscreen rendering (headless snapshots and tests). The requested
    /// limits start from the WebGL2 downlevel set so a desktop build cannot
    /// accidentally depend on features Android GLES3 does not expose.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn request(
        instance: &wgpu::Instance,
        compatible_surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, RenderError> {
        pollster::block_on(Self::request_async(instance, compatible_surface))
    }

    /// Request an adapter and device without blocking the calling thread.
    pub async fn request_async(
        instance: &wgpu::Instance,
        compatible_surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, RenderError> {
        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface,
                apply_limit_buckets: false,
            })
            .await
        {
            Ok(adapter) => adapter,
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            Err(first) if compatible_surface.is_none() => {
                // Headless tools can fall back to a software adapter.
                instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        force_fallback_adapter: true,
                        compatible_surface: None,
                        apply_limit_buckets: false,
                    })
                    .await
                    .map_err(|second| {
                        RenderError::AdapterRequest(format!("{first:?}; fallback: {second:?}"))
                    })?
            }
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            Err(first) => instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    force_fallback_adapter: true,
                    compatible_surface,
                    apply_limit_buckets: false,
                })
                .await
                .map_err(|second| {
                    RenderError::AdapterRequest(format!("{first:?}; fallback: {second:?}"))
                })?,
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            Err(error) => return Err(RenderError::AdapterRequest(format!("{error:?}"))),
        };

        let required_limits =
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("MindPalace"),
                required_features: wgpu::Features::empty(),
                required_limits,
                ..Default::default()
            })
            .await
            .map_err(|error| RenderError::DeviceRequest(format!("{error:?}")))?;
        let device_lost = Arc::new(AtomicBool::new(false));
        let lost = Arc::clone(&device_lost);
        device.set_device_lost_callback(move |reason, message| {
            lost.store(true, Ordering::Release);
            if !matches!(reason, wgpu::DeviceLostReason::Destroyed) {
                log::error!("GPU device lost ({reason:?}): {message}");
            }
        });
        let device_id = handles::next_arena_id();
        let uncaptured: Arc<dyn wgpu::UncapturedErrorHandler> =
            Arc::new(move |error: wgpu::Error| {
                let message = format!("uncaptured wgpu error: {error}");
                crate::gpu_error::store_gpu_error_for(u64::from(device_id.get()), message.clone());
                crate::gpu_error::store_gpu_error(message);
            });
        device.on_uncaptured_error(uncaptured);

        let info = adapter.get_info();
        log::info!(
            "gpu adapter: {} ({:?}, {:?})",
            info.name,
            info.backend,
            info.device_type
        );

        Ok(Self {
            adapter,
            device,
            queue,
            device_id,
            device_lost,
            depth_failed: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Unique identifier stamped onto GPU resource handles created on this device.
    pub fn device_id(&self) -> std::num::NonZeroU32 {
        self.device_id
    }

    /// Record a failed depth attachment without changing interactive rendering.
    pub fn mark_depth_failed(&self) {
        self.depth_failed.store(true, Ordering::Relaxed);
    }

    /// Consume failures on this context. Take before and after recording a snapshot.
    pub fn take_depth_failed(&self) -> bool {
        self.depth_failed.swap(false, Ordering::Relaxed)
    }

    fn is_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }
}

/// A configured window surface.
pub struct SurfaceState {
    /// Surface.
    pub surface: wgpu::Surface<'static>,
    /// Config.
    pub config: wgpu::SurfaceConfiguration,
    /// Texture view format used when rendering to swapchain frames (sRGB view
    /// over a linear surface when supported, otherwise `config.format`).
    pub view_format: wgpu::TextureFormat,
}

/// The resources a frame recorder may use.
/// Per-frame drawing context handed to `RenderPipeline::draw` and `RenderStage::draw`.
///
/// Higher layers record backend-agnostic commands into [`Self::cmd`] targeting
/// [`Self::target`] without touching `wgpu` directly.
pub struct FrameContext<'a> {
    /// Backend.
    pub backend: &'a mut dyn GpuBackend,
    /// Command.
    pub cmd: &'a mut CommandList,
    /// Target.
    pub target: RenderTargetRef,
    /// Format.
    pub format: TextureFormat,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Only the first owning pipeline may clear the color attachment.
    pub clear_this_pass: bool,
    /// Clear color.
    pub clear_color: Color,
}

/// A composable draw stage that records into the framework's single
/// command encoder.
pub trait RenderPipeline {
    /// Name.
    fn name(&self) -> &'static str;
    /// Whether this stage initializes the colour attachment itself.
    fn clears_color(&self) -> bool {
        false
    }
    /// Draw.
    fn draw(&mut self, frame: &mut FrameContext<'_>);
}
/// Format-keyed bookkeeping for pipelines owned by higher layers.
///
/// `mp_render` no longer owns a 2D pipeline, but it still tracks which surface
/// formats it has seen so a caller can rebuild its renderer when the swapchain
/// format changes (foldable displays and HDR panels can do that).
#[derive(Clone, Debug, Default)]
pub struct PipelineCache {
    formats: Vec<wgpu::TextureFormat>,
}

impl PipelineCache {
    /// Contains.
    pub fn contains(&self, format: wgpu::TextureFormat) -> bool {
        self.formats.contains(&format)
    }

    /// Register.
    pub fn register(&mut self, format: wgpu::TextureFormat) {
        if !self.contains(format) {
            self.formats.push(format);
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.formats.clear();
    }

    /// Formats.
    pub fn formats(&self) -> &[wgpu::TextureFormat] {
        &self.formats
    }
}

/// Owns the GPU lifetime and the current surface.
pub struct RenderManager {
    instance: wgpu::Instance,
    gpu: Option<GpuContext>,
    backend: Option<WgpuBackend>,
    frame_cmd: CommandList,
    surface: Option<SurfaceState>,
    pipelines: PipelineCache,
    clear_color: Color,
    browser_backend: BrowserBackend,
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    browser_webgpu_active: bool,
}

impl RenderManager {
    /// Create the instance eagerly; the device is created on the first surface.
    pub fn new() -> Self {
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        let instance = web::browser_instance_sync();
        Self {
            instance,
            gpu: None,
            backend: None,
            frame_cmd: CommandList::new(),
            surface: None,
            pipelines: PipelineCache::default(),
            clear_color: Color::new(0.03, 0.03, 0.05, 1.0),
            browser_backend: BrowserBackend::Auto,
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            browser_webgpu_active: false,
        }
    }

    /// Create a browser render manager with an explicit backend request.
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    pub async fn new_browser(backend: BrowserBackend) -> Self {
        let (instance, browser_webgpu_active) = web::browser_instance(backend).await;
        Self {
            instance,
            gpu: None,
            backend: None,
            frame_cmd: CommandList::new(),
            surface: None,
            pipelines: PipelineCache::default(),
            clear_color: Color::new(0.03, 0.03, 0.05, 1.0),
            browser_backend: backend,
            browser_webgpu_active,
        }
    }

    /// The browser backend requested before adapter acquisition.
    pub fn requested_browser_backend(&self) -> BrowserBackend {
        self.browser_backend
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
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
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
            let gpu = GpuContext::request(&self.instance, Some(&surface))?;
            self.backend = Some(WgpuBackend::new(gpu.clone()));
            self.gpu = Some(gpu);
        }
        self.attach_surface(surface, width, height)
    }

    fn attach_surface(
        &mut self,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<(), RenderError> {
        let Some(gpu) = self.gpu.as_ref() else {
            return Err(RenderError::DeviceRequest(
                "GPU context missing while attaching surface".into(),
            ));
        };
        let (config, view_format) = configure_surface(&surface, gpu, width, height, None)?;

        self.pipelines.register(view_format);
        log::info!(
            "surface initialised {}x{} format={:?} view_format={:?}",
            config.width,
            config.height,
            config.format,
            view_format
        );
        self.surface = Some(SurfaceState {
            surface,
            config,
            view_format,
        });
        Ok(())
    }

    /// Forget the surface but keep the device alive.
    pub fn terminate_surface(&mut self) {
        if self.surface.take().is_some() {
            log::info!("surface terminated; device retained");
        }
    }

    /// Whether wgpu reported that the current device is no longer usable.
    pub fn device_lost(&self) -> bool {
        self.gpu.as_ref().is_some_and(GpuContext::is_lost)
    }

    /// Drop the swapchain and device after callers release their GPU resources.
    /// The next `init_surface` requests a fresh adapter and device.
    pub fn reset_device(&mut self) {
        self.surface = None;
        self.gpu = None;
        self.backend = None;
        self.pipelines.clear();
    }

    /// Re-query capabilities and reconfigure the existing surface.
    pub fn reconfigure(&mut self) -> Option<wgpu::TextureFormat> {
        match self.reconfigure_checked() {
            ReconfigureOutcome::FormatChanged(format) => Some(format),
            ReconfigureOutcome::Unchanged
            | ReconfigureOutcome::DeviceLost
            | ReconfigureOutcome::Failed => None,
        }
    }

    fn reconfigure_checked(&mut self) -> ReconfigureOutcome {
        if self.device_lost() {
            return ReconfigureOutcome::DeviceLost;
        }
        let Some(surface_state) = self.surface.as_mut() else {
            return ReconfigureOutcome::Failed;
        };
        let Some(gpu) = self.gpu.as_ref() else {
            return ReconfigureOutcome::Failed;
        };
        let width = surface_state.config.width;
        let height = surface_state.config.height;
        match configure_surface(
            &surface_state.surface,
            gpu,
            width,
            height,
            Some(surface_state.config.format),
        ) {
            Ok((config, view_format)) => {
                let changed = (view_format != surface_state.view_format).then_some(view_format);
                self.pipelines.register(view_format);
                surface_state.config = config;
                surface_state.view_format = view_format;
                log::debug!("surface reconfigured {width}x{height} view_format={view_format:?}");
                match changed {
                    Some(format) => ReconfigureOutcome::FormatChanged(format),
                    None => ReconfigureOutcome::Unchanged,
                }
            }
            Err(error) => {
                log::error!("surface reconfigure failed: {error}");
                if gpu.is_lost() {
                    ReconfigureOutcome::DeviceLost
                } else {
                    ReconfigureOutcome::Failed
                }
            }
        }
    }

    /// Resize the swapchain. No-op when the size is unchanged or no surface is
    /// attached.
    pub fn resize(&mut self, width: u32, height: u32) {
        if self.device_lost() {
            return;
        }
        let Some(gpu) = self.gpu.as_ref() else {
            return;
        };
        let max_dim = gpu.device.limits().max_texture_dimension_2d.max(1);
        let width = width.clamp(1, max_dim);
        let height = height.clamp(1, max_dim);
        let Some(surface_state) = self.surface.as_mut() else {
            return;
        };
        if surface_state.config.width == width && surface_state.config.height == height {
            return;
        }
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

    /// Clear color.
    pub fn clear_color(&self) -> Color {
        self.clear_color
    }

    /// Acquire, clear and present one frame with no draw calls (M0 path).
    pub fn render_frame(&mut self) -> FrameStatus {
        self.render_frame_with(|_| {})
    }

    /// Acquire, clear, let `record` draw into the frame, then present.
    pub fn render_frame_with<F>(&mut self, record: F) -> FrameStatus
    where
        F: FnOnce(&mut FrameContext<'_>),
    {
        self.render_frame_with_clear(true, record)
    }

    /// Acquire, optionally clear, let `record` draw into the frame, then present.
    ///
    /// Pass `clear_first = false` when the first recorded stage clears the
    /// colour attachment itself (so subsequent stages composite with
    /// [`LoadOp::Load`] without an extra clear pass).
    pub fn render_frame_with_clear<F>(&mut self, clear_first: bool, record: F) -> FrameStatus
    where
        F: FnOnce(&mut FrameContext<'_>),
    {
        let clear_color = self.clear_color;
        let mut record = Some(record);
        self.render_frame_inner(clear_first, &mut |backend, cmd, format, width, height| {
            let mut context = FrameContext {
                backend,
                cmd,
                target: RenderTargetRef::Surface,
                format,
                width,
                height,
                clear_this_pass: !clear_first,
                clear_color,
            };
            if let Some(record) = record.take() {
                record(&mut context);
            }
        })
    }

    /// Acquire, clear unless the first pipeline owns the clear, run every
    /// pipeline in slice order into the same command list, submit, and present.
    pub fn render_frame_with_pipelines(
        &mut self,
        pipelines: &mut [&mut dyn RenderPipeline],
    ) -> FrameStatus {
        let clear_color = self.clear_color;
        self.render_frame_inner(false, &mut |backend, cmd, format, width, height| {
            record_pipeline_list(
                &mut FrameContext {
                    backend,
                    cmd,
                    target: RenderTargetRef::Surface,
                    format,
                    width,
                    height,
                    clear_this_pass: false,
                    clear_color,
                },
                clear_color,
                pipelines,
            );
        })
    }

    #[allow(clippy::type_complexity)]
    fn render_frame_inner(
        &mut self,
        clear_first: bool,
        record: &mut dyn FnMut(&mut dyn GpuBackend, &mut CommandList, TextureFormat, u32, u32),
    ) -> FrameStatus {
        if self.device_lost() {
            return FrameStatus::DeviceLost;
        }
        let Some(surface_state) = self.surface.as_ref() else {
            return FrameStatus::NoSurface;
        };
        let Some(gpu) = self.gpu.as_ref() else {
            return FrameStatus::NoDevice;
        };
        let Some(backend) = self.backend.as_mut() else {
            return FrameStatus::NoDevice;
        };
        let acquisition = surface_state.surface.get_current_texture();
        if gpu.is_lost() {
            return FrameStatus::DeviceLost;
        }

        let (frame, suboptimal) = match acquisition {
            wgpu::CurrentSurfaceTexture::Success(texture) => (texture, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
            wgpu::CurrentSurfaceTexture::Timeout => return FrameStatus::Skipped,
            wgpu::CurrentSurfaceTexture::Occluded => return FrameStatus::Skipped,
            wgpu::CurrentSurfaceTexture::Outdated => {
                return map_reconfigure_outcome(self.reconfigure_checked());
            }
            wgpu::CurrentSurfaceTexture::Lost => return FrameStatus::Lost,
            wgpu::CurrentSurfaceTexture::Validation => {
                log::error!("surface validation error while acquiring frame");
                return FrameStatus::Skipped;
            }
        };

        let config = &surface_state.config;
        let view_format = surface_state.view_format;
        let format = backend_wgpu_convert::from_wgpu_format(view_format);
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(view_format),
            ..Default::default()
        });
        self.frame_cmd.reset();
        if clear_first {
            let clear = if format.is_srgb() {
                self.clear_color
            } else {
                encode_clear_color_srgb(self.clear_color)
            };
            self.frame_cmd.clear_color(RenderTargetRef::Surface, clear);
        }
        record(
            backend,
            &mut self.frame_cmd,
            format,
            config.width,
            config.height,
        );

        if gpu.is_lost() {
            return FrameStatus::DeviceLost;
        }
        if let Err(error) = backend.submit_with_surface(&self.frame_cmd, &view) {
            log::error!("surface command list submit failed: {error}");
            return FrameStatus::Skipped;
        }
        if gpu.is_lost() {
            return FrameStatus::DeviceLost;
        }
        // Non-blocking poll: drives callbacks without stalling the frame.
        if let Err(error) = gpu.device.poll(wgpu::PollType::Poll) {
            log::warn!("device poll failed: {error}");
        }
        if gpu.is_lost() {
            return FrameStatus::DeviceLost;
        }
        gpu.queue.present(frame);
        if gpu.is_lost() {
            return FrameStatus::DeviceLost;
        }
        if suboptimal {
            // The swapchain is usable but no longer optimal; reconfigure after
            // presentation so the next frame matches the new surface state.
            if let Some(format) = self.reconfigure() {
                return FrameStatus::FormatChanged(format);
            }
        }
        FrameStatus::Presented
    }
    /// Cloneable handle to the active `WgpuBackend`, created lazily alongside `GpuContext`.
    pub fn backend(&self) -> Option<WgpuBackend> {
        self.backend.clone()
    }

    /// Current surface format in backend-agnostic representation.
    pub fn surface_texture_format(&self) -> Option<TextureFormat> {
        self.surface
            .as_ref()
            .map(|state| backend_wgpu_convert::from_wgpu_format(state.view_format))
    }

    /// Acquire the swapchain frame, submit a recorded [`CommandList`] resolving
    /// [`RenderTargetRef::Surface`] internally, and present.
    pub fn render_command_list(&mut self, list: &CommandList) -> FrameStatus {
        if self.device_lost() {
            return FrameStatus::DeviceLost;
        }
        let Some(surface_state) = self.surface.as_ref() else {
            return FrameStatus::NoSurface;
        };
        let Some(gpu) = self.gpu.as_ref() else {
            return FrameStatus::NoDevice;
        };
        let Some(backend) = self.backend.as_mut() else {
            return FrameStatus::NoDevice;
        };
        let acquisition = surface_state.surface.get_current_texture();
        if gpu.is_lost() {
            return FrameStatus::DeviceLost;
        }
        let (frame, suboptimal) = match acquisition {
            wgpu::CurrentSurfaceTexture::Success(texture) => (texture, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
            wgpu::CurrentSurfaceTexture::Timeout => return FrameStatus::Skipped,
            wgpu::CurrentSurfaceTexture::Occluded => return FrameStatus::Skipped,
            wgpu::CurrentSurfaceTexture::Outdated => {
                return map_reconfigure_outcome(self.reconfigure_checked());
            }
            wgpu::CurrentSurfaceTexture::Lost => return FrameStatus::Lost,
            wgpu::CurrentSurfaceTexture::Validation => {
                log::error!("surface validation error while acquiring frame");
                return FrameStatus::Skipped;
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(surface_state.view_format),
            ..Default::default()
        });
        if let Err(error) = backend.submit_with_surface(list, &view) {
            log::error!("command list submission failed: {error}");
            return FrameStatus::Skipped;
        }
        if gpu.is_lost() {
            return FrameStatus::DeviceLost;
        }
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        gpu.queue.present(frame);
        if gpu.is_lost() {
            return FrameStatus::DeviceLost;
        }
        if suboptimal && let Some(format) = self.reconfigure() {
            return FrameStatus::FormatChanged(format);
        }
        FrameStatus::Presented
    }

    /// Compile a [`RenderGraph`] and submit it against the swapchain surface.
    pub fn render_graph(&mut self, graph: &mut RenderGraph) -> FrameStatus {
        let cmd = match graph.compile() {
            Ok(cmd) => cmd,
            Err(error) => {
                log::error!("render graph compile failed: {error}");
                return FrameStatus::Skipped;
            }
        };
        self.render_command_list(cmd)
    }

    /// GPU.
    pub fn gpu(&self) -> Option<&GpuContext> {
        self.gpu.as_ref()
    }

    /// Surface format.
    pub fn surface_format(&self) -> Option<wgpu::TextureFormat> {
        self.surface.as_ref().map(|state| state.config.format)
    }

    /// Size.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.surface
            .as_ref()
            .map(|state| (state.config.width, state.config.height))
    }

    /// Return `true` if it has surface.
    pub fn has_surface(&self) -> bool {
        self.surface.is_some()
    }

    /// Pipelines.
    pub fn pipelines(&self) -> &PipelineCache {
        &self.pipelines
    }
}

impl Default for RenderManager {
    fn default() -> Self {
        Self::new()
    }
}

fn configure_surface(
    surface: &wgpu::Surface<'_>,
    gpu: &GpuContext,
    width: u32,
    height: u32,
    current: Option<wgpu::TextureFormat>,
) -> Result<(wgpu::SurfaceConfiguration, wgpu::TextureFormat), RenderError> {
    // Capabilities must be re-queried: a new native window can support a
    // different set of formats/present modes than the old one.
    let capabilities = surface.get_capabilities(&gpu.adapter);
    if !capabilities
        .usages
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
    {
        return Err(RenderError::NoCompatibleFormat);
    }
    let format = choose_format(&capabilities, current).ok_or(RenderError::NoCompatibleFormat)?;
    let supports_view_formats = gpu
        .adapter
        .get_downlevel_capabilities()
        .flags
        .contains(wgpu::DownlevelFlags::SURFACE_VIEW_FORMATS);
    let (view_format, view_formats) = resolve_surface_view_format(format, supports_view_formats);
    let present_mode = capabilities
        .present_modes
        .iter()
        .copied()
        .find(|mode| *mode == wgpu::PresentMode::Fifo)
        .or_else(|| capabilities.present_modes.first().copied())
        .unwrap_or(wgpu::PresentMode::Fifo);
    let alpha_mode = capabilities
        .alpha_modes
        .first()
        .copied()
        .unwrap_or(wgpu::CompositeAlphaMode::Opaque);
    let max_dim = gpu.device.limits().max_texture_dimension_2d.max(1);

    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: width.clamp(1, max_dim),
        height: height.clamp(1, max_dim),
        present_mode,
        alpha_mode,
        view_formats,
        desired_maximum_frame_latency: 2,
    };
    surface.configure(&gpu.device, &config);
    if gpu.is_lost() {
        return Err(RenderError::DeviceRequest(
            "GPU device lost while configuring the surface".into(),
        ));
    }
    Ok((config, view_format))
}

/// Choose the swapchain texture view format and `view_formats` list.
///
/// Browser WebGPU surfaces commonly advertise only linear `Bgra8Unorm` /
/// `Rgba8Unorm`; when `SURFACE_VIEW_FORMATS` is supported we request an sRGB
/// view so shader output matches native `Rgba8UnormSrgb` targets without
/// darkening authored colours by `^2.2`.
pub(crate) fn resolve_surface_view_format(
    format: wgpu::TextureFormat,
    supports_view_formats: bool,
) -> (wgpu::TextureFormat, Vec<wgpu::TextureFormat>) {
    if !is_srgb(format)
        && supports_view_formats
        && matches!(
            format,
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
        )
    {
        let srgb = format.add_srgb_suffix();
        (srgb, vec![srgb])
    } else {
        (format, Vec::new())
    }
}

/// Apply the exact IEC 61966-2-1 linear-to-sRGB transfer to one channel in `[0, 1]`.
pub(crate) fn linear_to_srgb_channel(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Encode a linear clear color as sRGB when clearing a non-sRGB swapchain view.
fn encode_clear_color_srgb(color: Color) -> Color {
    Color::new(
        linear_to_srgb_channel(color.r),
        linear_to_srgb_channel(color.g),
        linear_to_srgb_channel(color.b),
        color.a,
    )
}

fn choose_format(
    capabilities: &wgpu::SurfaceCapabilities,
    current: Option<wgpu::TextureFormat>,
) -> Option<wgpu::TextureFormat> {
    if let Some(f) = current
        && capabilities.formats.contains(&f)
        && backend_wgpu_convert::try_from_wgpu_format(f).is_some()
    {
        return Some(f);
    }
    // Prefer an sRGB surface so shader output matches authored colours. Fall
    // back to the driver's preferred supported format otherwise.
    capabilities
        .formats
        .iter()
        .copied()
        .filter(|format| backend_wgpu_convert::try_from_wgpu_format(*format).is_some())
        .find(|format| is_srgb(*format))
        .or_else(|| {
            capabilities
                .formats
                .iter()
                .copied()
                .find(|format| backend_wgpu_convert::try_from_wgpu_format(*format).is_some())
        })
}

fn is_srgb(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb
    )
}

fn needs_initial_clear(pipelines: &[&mut dyn RenderPipeline]) -> bool {
    pipelines.first().is_none_or(|p| !p.clears_color())
}

/// Record the same pipeline list against either a surface or offscreen target.
pub fn record_pipeline_list(
    frame: &mut FrameContext<'_>,
    clear_color: Color,
    pipelines: &mut [&mut dyn RenderPipeline],
) {
    frame.clear_color = clear_color;
    let clear_first = needs_initial_clear(pipelines);
    if clear_first {
        frame.cmd.clear_color(frame.target, clear_color);
    }
    for (index, pipeline) in pipelines.iter_mut().enumerate() {
        frame.clear_this_pass = index == 0 && !clear_first;
        pipeline.draw(frame);
    }
    frame.clear_this_pass = false;
}

/// Convert an authored sRGB clear colour to wgpu's linear attachment value.
pub fn to_wgpu_color(color: Color) -> wgpu::Color {
    let [r, g, b, a] = color.to_linear();
    wgpu::Color {
        r: f64::from(r),
        g: f64::from(g),
        b: f64::from(b),
        a: f64::from(a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_pipeline_decides_clear_ownership() {
        struct Stage(bool);
        impl RenderPipeline for Stage {
            fn name(&self) -> &'static str {
                "test"
            }
            fn clears_color(&self) -> bool {
                self.0
            }
            fn draw(&mut self, _: &mut FrameContext<'_>) {
                unreachable!()
            }
        }
        let (mut load, mut clear) = (Stage(false), Stage(true));
        assert!(needs_initial_clear(&[]));
        assert!(needs_initial_clear(&[&mut load]));
        assert!(needs_initial_clear(&[&mut load, &mut clear]));
        assert!(!needs_initial_clear(&[&mut clear, &mut load]));
    }

    #[test]
    fn render_manager_starts_without_surface_or_device() {
        let mut manager = RenderManager::new();
        assert!(!manager.has_surface());
        assert!(manager.gpu().is_none());
        assert_eq!(manager.size(), None);
        assert_eq!(manager.render_frame(), FrameStatus::NoSurface);
        assert_eq!(
            manager.render_frame_with_pipelines(&mut []),
            FrameStatus::NoSurface
        );
    }

    #[test]
    fn browser_backend_default_and_names() {
        let backend = BrowserBackend::default();
        assert_eq!(backend, BrowserBackend::Auto);
        assert_eq!(BrowserBackend::Auto.as_str(), "auto");
        assert_eq!(BrowserBackend::WebGpu.as_str(), "webgpu");
        assert_eq!(BrowserBackend::WebGl2.as_str(), "webgl2");
        assert_eq!(BrowserBackend::WebGpu.to_string(), "webgpu");
    }

    #[test]
    fn browser_backend_matching_and_fallback_policy() {
        assert!(browser_backend_matches(
            BrowserBackend::Auto,
            wgpu::Backend::BrowserWebGpu
        ));
        assert!(browser_backend_matches(
            BrowserBackend::Auto,
            wgpu::Backend::Gl
        ));
        assert!(!browser_backend_matches(
            BrowserBackend::Auto,
            wgpu::Backend::Vulkan
        ));
        assert!(browser_backend_matches(
            BrowserBackend::WebGpu,
            wgpu::Backend::BrowserWebGpu
        ));
        assert!(!browser_backend_matches(
            BrowserBackend::WebGpu,
            wgpu::Backend::Gl
        ));
        assert!(browser_backend_matches(
            BrowserBackend::WebGl2,
            wgpu::Backend::Gl
        ));
        assert!(!browser_backend_matches(
            BrowserBackend::WebGl2,
            wgpu::Backend::BrowserWebGpu
        ));

        assert!(should_fallback_to_webgl2(BrowserBackend::Auto, true));
        assert!(!should_fallback_to_webgl2(BrowserBackend::Auto, false));
        assert!(!should_fallback_to_webgl2(BrowserBackend::WebGpu, true));
        assert!(!should_fallback_to_webgl2(BrowserBackend::WebGl2, true));
    }

    #[test]
    fn srgb_formats_are_detected() {
        assert!(is_srgb(wgpu::TextureFormat::Rgba8UnormSrgb));
        assert!(is_srgb(wgpu::TextureFormat::Bgra8UnormSrgb));
        assert!(!is_srgb(wgpu::TextureFormat::Rgba8Unorm));
    }

    #[test]
    fn resolve_surface_view_format_prefers_srgb_when_supported() {
        let (vf, vfs) = resolve_surface_view_format(wgpu::TextureFormat::Bgra8Unorm, true);
        assert_eq!(vf, wgpu::TextureFormat::Bgra8UnormSrgb);
        assert_eq!(vfs, vec![wgpu::TextureFormat::Bgra8UnormSrgb]);

        let (vf, vfs) = resolve_surface_view_format(wgpu::TextureFormat::Rgba8Unorm, false);
        assert_eq!(vf, wgpu::TextureFormat::Rgba8Unorm);
        assert!(vfs.is_empty());

        let (vf, vfs) = resolve_surface_view_format(wgpu::TextureFormat::Rgba8UnormSrgb, true);
        assert_eq!(vf, wgpu::TextureFormat::Rgba8UnormSrgb);
        assert!(vfs.is_empty());
    }

    #[test]
    fn linear_to_srgb_matches_authored_hex_within_tolerance() {
        let srgb_to_linear = |u: u8| -> f32 {
            let c = f32::from(u) / 255.0;
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        for (ch, authored) in [("r", 54u8), ("g", 51u8), ("b", 64u8)] {
            let lin = srgb_to_linear(authored);
            let enc = (linear_to_srgb_channel(lin) * 255.0).round() as u8;
            let diff = enc.abs_diff(authored);
            assert!(diff <= 3, "channel {ch}: got {enc}, expected {authored}");
        }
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

mod async_backend;
pub mod backend;
pub mod backend_headless;
pub mod backend_wgpu;
mod backend_wgpu_async;
mod backend_wgpu_convert;
mod backend_wgpu_encode;
pub mod command_list;
pub mod handles;
pub mod render_graph;
pub mod types;

pub use async_backend::AsyncBackend;
pub use backend::{AsyncGpuBackend, GpuBackend};
pub use backend_headless::{
    HeadlessRecorderBackend, RecordedBindGroup, RecordedDraw, RecordedDrawKind, RecordedFrame,
    RecordedPassTrace, RecordedUpload,
};
pub use backend_wgpu::WgpuBackend;
pub use command_list::{
    BufferUpload, CommandList, DrawCmd, MAX_DYNAMIC_OFFSETS, PassRecorder, RecordedPass,
};
pub use handles::{
    BindGroupId, BindGroupLayoutId, BufferId, NodeId, PipelineId, RenderTargetId, RenderTargetRef,
    SamplerId, TextureId,
};
pub use render_graph::{RenderGraph, RenderGraphError, ViewportNodeDesc};
pub use types::{
    AdapterInfo, AddressMode, BackendLimits, BindGroupEntryDesc, BindGroupLayoutEntryDesc,
    BindingType, BlendModeDesc, BufferDesc, BufferUsage, ColorAttachmentDesc, ColorWriteMask,
    CompareFunc, CullMode, DepthBiasDesc, DepthStencilAttachmentDesc, DepthStencilDesc, FilterMode,
    FormatFeatures, IndexFormat, LoadOp, PipelineDesc, RenderPassDesc, RenderTargetDesc,
    RenderTargetInfo, SamplerDesc, Scissor, ShaderStage, StencilFaceDesc, StencilOp,
    StencilStateDesc, StoreOp, TextureDesc, TextureFormat, TextureUsage, VertexAttributeDesc,
    VertexBufferLayoutDesc, VertexFormat, VertexStepMode, Viewport,
};

mod gpu_error;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use gpu_error::capture_validation;
pub use gpu_error::{
    capture_validation_async, first_gpu_error, store_gpu_error_for, take_gpu_error,
    take_gpu_error_for,
};

mod capture;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
mod capture_format;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use capture::capture_offscreen_rgba;
pub use capture::clear_color_pass;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use capture::swizzle_bgra_to_rgba;

mod texture;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use texture::create_texture_checked;
pub use texture::{create_texture, create_texture_checked_async};

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod web;
#[test]
fn reconfigure_preserves_current_supported_surface_format() {
    use wgpu::TextureFormat::*;
    let caps = wgpu::SurfaceCapabilities {
        formats: vec![Bgra8UnormSrgb, Rgba8Unorm],
        ..Default::default()
    };
    assert_eq!(choose_format(&caps, Some(Rgba8Unorm)), Some(Rgba8Unorm));
    assert_eq!(
        choose_format(&caps, Some(Rgba16Float)),
        Some(Bgra8UnormSrgb)
    );
}

#[test]
fn reconfigure_outcome_maps_failures_to_lost_or_device_lost() {
    use wgpu::TextureFormat::*;
    assert_eq!(
        map_reconfigure_outcome(ReconfigureOutcome::Unchanged),
        FrameStatus::Reconfigured
    );
    assert_eq!(
        map_reconfigure_outcome(ReconfigureOutcome::FormatChanged(Rgba8UnormSrgb)),
        FrameStatus::FormatChanged(Rgba8UnormSrgb)
    );
    assert_eq!(
        map_reconfigure_outcome(ReconfigureOutcome::DeviceLost),
        FrameStatus::DeviceLost
    );
    assert_eq!(
        map_reconfigure_outcome(ReconfigureOutcome::Failed),
        FrameStatus::Lost
    );
}
