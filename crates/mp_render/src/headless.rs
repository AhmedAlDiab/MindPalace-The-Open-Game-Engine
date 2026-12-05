//! Offscreen renderer used by `mp snap` and screenshot tests.
//!
//! No window or surface is created. The scene renders into an
//! `Rgba8UnormSrgb` texture, which is copied into a padded readback buffer and
//! returned as tightly packed RGBA8 bytes. PNG encoding lives in `mp_tools` so
//! this crate stays platform-neutral.

use mp_core::Color;

use crate::quad::QuadInstance;
use crate::sdf::{CameraView, DEFAULT_SDF_SHADER, SdfPipeline, ViewportRect};
use crate::{GpuContext, RenderError};

pub struct HeadlessRenderer {
    gpu: GpuContext,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    sdf: SdfPipeline,
    width: u32,
    height: u32,
}

impl HeadlessRenderer {
    pub fn new(width: u32, height: u32) -> Result<Self, RenderError> {
        let width = width.max(1);
        let height = height.max(1);

        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());

        let adapter =
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
                apply_limit_buckets: false,
            })) {
                Ok(adapter) => adapter,
                Err(first) => {
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        force_fallback_adapter: true,
                        compatible_surface: None,
                        apply_limit_buckets: false,
                    }))
                    .map_err(|second| {
                        RenderError::AdapterRequest(format!("{first:?}; fallback: {second:?}"))
                    })?
                }
            };

        let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("mp-headless"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(|error| RenderError::DeviceRequest(format!("{error:?}")))?;

        let texture = device.create_texture(&wgpu::TextureDescriptor {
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
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sdf = SdfPipeline::new(
            &device,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            DEFAULT_SDF_SHADER,
        )
        .map_err(RenderError::Shader)?;

        log::info!(
            "headless renderer: {} ({:?}) {}x{}",
            adapter.get_info().name,
            adapter.get_info().backend,
            width,
            height
        );

        Ok(Self {
            gpu: GpuContext {
                adapter,
                device,
                queue,
            },
            texture,
            view,
            sdf,
            width,
            height,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Render one frame. `clear` is linear RGBA.
    pub fn render(
        &mut self,
        clear: Color,
        instances: &[QuadInstance],
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
    ) {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mp-headless-encoder"),
            });

        {
            let _clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mp-headless-clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(clear.r),
                            g: f64::from(clear.g),
                            b: f64::from(clear.b),
                            a: f64::from(clear.a),
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        self.sdf.render(
            &self.gpu.device,
            &self.gpu.queue,
            &mut encoder,
            &self.view,
            instances,
            canvas,
            camera,
            viewport,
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

        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mp-headless-readback"),
            size: u64::from(padded_bytes_per_row) * u64::from(self.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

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
        match SdfPipeline::new(
            &self.gpu.device,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            source,
        ) {
            Ok(pipeline) => {
                self.sdf = pipeline;
                true
            }
            Err(error) => {
                log::error!("shader reload rejected: {error}");
                false
            }
        }
    }

    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.gpu.adapter.get_info()
    }
}
