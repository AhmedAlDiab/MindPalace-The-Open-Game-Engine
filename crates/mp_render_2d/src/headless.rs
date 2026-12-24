//! Offscreen 2D renderer used by `mp snap` and screenshot tests.
//!
//! No window or surface is created. The scene renders into an
//! `Rgba8UnormSrgb` texture, which is copied into a padded readback buffer and
//! returned as tightly packed RGBA8 bytes. PNG encoding lives in `mp_tools`, so
//! this crate stays platform-neutral and Android never links a PNG decoder.

use mp_core::Color;
use mp_render::{GpuContext, RenderError};

use crate::batch::QuadBatch;
use crate::pipeline::{CameraView, ViewportRect};
use crate::quad::QuadInstance;
use crate::renderer::Renderer2D;

/// Offscreen target plus a [`Renderer2D`].
pub struct HeadlessRenderer {
    pub(crate) gpu: GpuContext,
    pub(crate) texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) renderer: Renderer2D,
    pub(crate) batch: QuadBatch,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl HeadlessRenderer {
    pub fn new(width: u32, height: u32) -> Result<Self, RenderError> {
        let width = width.max(1);
        let height = height.max(1);

        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let gpu = GpuContext::request(&instance, None)?;

        let texture = mp_render::create_texture_checked(
            &gpu.device,
            &wgpu::TextureDescriptor {
                label: Some("mp-headless-target"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
        )
        .map_err(RenderError::Readback)?;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let renderer =
            Renderer2D::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8UnormSrgb)
                .map_err(RenderError::Shader)?;

        log::info!(
            "headless 2d renderer: {} ({:?}) {}x{}",
            gpu.adapter.get_info().name,
            gpu.adapter.get_info().backend,
            width,
            height
        );

        Ok(Self {
            gpu,
            texture,
            view,
            renderer,
            batch: QuadBatch::new(),
            width,
            height,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Device/queue access for baked texture upload during renderer setup or
    /// hot reload. Simulation code never needs this.
    pub fn gpu(&self) -> &GpuContext {
        &self.gpu
    }

    pub fn renderer(&self) -> &Renderer2D {
        &self.renderer
    }

    pub fn renderer_mut(&mut self) -> &mut Renderer2D {
        &mut self.renderer
    }

    /// Render one frame using an sRGB clear colour.
    pub fn render(
        &mut self,
        clear: Color,
        instances: &[QuadInstance],
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
    ) {
        self.render_pass(Some(clear), instances, canvas, camera, viewport, None);
    }

    /// Register a texture view with the owned 2D renderer (slot 0 is white).
    pub fn register_texture(&mut self, view: &wgpu::TextureView) -> u32 {
        self.renderer.register_texture(&self.gpu.device, view)
    }

    /// Register or replace a texture view at a specific slot (`slot > 0`).
    pub fn register_texture_at(&mut self, slot: u32, view: &wgpu::TextureView) {
        self.renderer
            .register_texture_at(&self.gpu.device, slot, view);
    }

    /// Clear the target once, let `record` add passes into the same encoder
    /// (e.g. a 3D depth pass with `LoadOp::Load` colour, then the 2D
    /// `LoadOp::Load` HUD), then submit.
    pub fn render_with<F>(&mut self, clear: Color, record: F)
    where
        F: FnOnce(
            &GpuContext,
            &mut wgpu::CommandEncoder,
            &wgpu::TextureView,
            &mut Renderer2D,
            &mut QuadBatch,
        ),
    {
        self.render_with_clear(Some(clear), record);
    }

    /// Optionally clear the target, let `record` add passes into the same
    /// encoder, then submit. Pass `clear = None` when the first recorded stage
    /// clears the colour attachment itself.
    pub fn render_with_clear<F>(&mut self, clear: Option<Color>, record: F)
    where
        F: FnOnce(
            &GpuContext,
            &mut wgpu::CommandEncoder,
            &wgpu::TextureView,
            &mut Renderer2D,
            &mut QuadBatch,
        ),
    {
        self.renderer.begin_frame();
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mp-headless-encoder"),
            });
        if let Some(clear) = clear {
            let _clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mp-headless-clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(mp_render::to_wgpu_color(clear)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        record(
            &self.gpu,
            &mut encoder,
            &self.view,
            &mut self.renderer,
            &mut self.batch,
        );
        self.gpu.queue.submit(Some(encoder.finish()));
        if let Err(error) = self.gpu.device.poll(wgpu::PollType::Poll) {
            log::warn!("headless poll failed: {error}");
        }
    }
    /// Copy the last rendered frame into tightly packed RGBA8 bytes.
    pub fn read_rgba(&self) -> Result<Vec<u8>, RenderError> {
        let unpadded_bytes_per_row = self.width * 4;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(256) * 256;

        let size = u64::from(padded_bytes_per_row) * u64::from(self.height);
        if size > self.gpu.device.limits().max_buffer_size {
            return Err(RenderError::Readback(
                "readback exceeds device limit".into(),
            ));
        }
        let scope = self
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mp-headless-readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(RenderError::Readback(error.to_string()));
        }

        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mp-headless-readback-encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.gpu.queue.submit(Some(encoder.finish()));

        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| RenderError::Readback(format!("{error:?}")))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|error| RenderError::Readback(format!("{error:?}")))?;

        let mut pixels = Vec::with_capacity((unpadded_bytes_per_row * self.height) as usize);
        for row in 0..self.height {
            let start = (row * padded_bytes_per_row) as usize;
            let end = start + unpadded_bytes_per_row as usize;
            pixels.extend_from_slice(&mapped[start..end]);
        }

        drop(mapped);
        buffer.unmap();
        Ok(pixels)
    }

    /// Change the WGSL source, keeping the old pipeline if validation fails.
    pub fn set_sdf_shader(&mut self, source: &str) -> bool {
        self.renderer.set_shader(&self.gpu.device, source)
    }

    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.gpu.adapter.get_info()
    }
}

#[test]
fn headless_target_rejects_oversized_dimensions() {
    assert!(HeadlessRenderer::new(u32::MAX, 1).is_err());
}
#[test]
fn rgba_texture_validation_error_returns_asset_error() {
    let h = HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu.device;
    let w = d.limits().max_texture_dimension_2d + 1;
    if w <= 16384 {
        assert!(matches!(
            crate::Texture2D::from_rgba8(
                d,
                &h.gpu.queue,
                w,
                1,
                &vec![0; w as usize * 4],
                false,
                "limit"
            ),
            Err(crate::AssetError::Texture(_))
        ));
    }
}
