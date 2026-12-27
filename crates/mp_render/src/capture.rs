//! On-demand offscreen RGBA8 GPU capture helper.
//!
//! Creates a temporary `RENDER_ATTACHMENT | COPY_SRC` texture and a
//! 256-byte row-aligned staging buffer only on frames where a screenshot is
//! explicitly requested, so idle frames pay zero memory or bandwidth cost and
//! swapchain usage flags never need `COPY_SRC`.

use crate::{Color, to_wgpu_color};
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use crate::{GpuContext, RenderError};

/// Swizzle packed BGRA8 pixels to RGBA8 in place when capturing a BGRA target.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn swizzle_bgra_to_rgba(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
}

/// Clear `view` to `color` using a standalone render pass.
pub fn clear_color_pass(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    color: Color,
) {
    let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("mp-clear-color-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(to_wgpu_color(color)),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
}

/// Render into a temporary offscreen `Rgba8UnormSrgb` texture and return
/// tightly packed RGBA8 bytes (`width * height * 4`).
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn capture_offscreen_rgba<F>(
    gpu: &GpuContext,
    width: u32,
    height: u32,
    record: F,
) -> Result<Vec<u8>, RenderError>
where
    F: FnOnce(&GpuContext, &mut wgpu::CommandEncoder, &wgpu::TextureView, wgpu::TextureFormat),
{
    if width == 0 || height == 0 {
        return Err(RenderError::Readback(
            "capture dimensions must be non-zero".into(),
        ));
    }
    let max_dim = gpu.device.limits().max_texture_dimension_2d;
    if width > max_dim || height > max_dim {
        return Err(RenderError::Readback(format!(
            "capture size {width}x{height} exceeds device limit {max_dim}"
        )));
    }
    let unpadded_bytes_per_row = width
        .checked_mul(4)
        .ok_or_else(|| RenderError::Readback("capture row size overflow".into()))?;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(256) * 256;
    let buffer_size = u64::from(padded_bytes_per_row)
        .checked_mul(u64::from(height))
        .ok_or_else(|| RenderError::Readback("capture buffer size overflow".into()))?;
    if buffer_size > gpu.device.limits().max_buffer_size {
        return Err(RenderError::Readback(
            "capture buffer exceeds device limit".into(),
        ));
    }

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mp-screenshot-target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mp-screenshot-readback"),
        size: buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("mp-screenshot-encoder"),
        });
    record(gpu, &mut encoder, &view, format);
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit(Some(encoder.finish()));

    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|error| RenderError::Readback(format!("{error:?}")))?;

    let mapped = slice
        .get_mapped_range()
        .map_err(|error| RenderError::Readback(format!("{error:?}")))?;
    let mut pixels = Vec::with_capacity((unpadded_bytes_per_row * height) as usize);
    for row in 0..height {
        let start = (row * padded_bytes_per_row) as usize;
        let end = start + unpadded_bytes_per_row as usize;
        pixels.extend_from_slice(&mapped[start..end]);
    }
    drop(mapped);
    buffer.unmap();
    Ok(pixels)
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
impl crate::WgpuBackend {
    /// Copy an offscreen render target created with `copy_src: true` into packed RGBA8 bytes.
    pub fn read_render_target_rgba(
        &self,
        target: crate::RenderTargetId,
    ) -> Result<Vec<u8>, RenderError> {
        let (width, height, color_texture) = {
            let store = self.lock();
            let info = store
                .targets
                .get(target.index(), target.generation())
                .ok_or_else(|| RenderError::Readback("invalid render target handle".into()))?;
            (info.width, info.height, info.color_texture)
        };
        let unpadded = width
            .checked_mul(4)
            .ok_or_else(|| RenderError::Readback("readback row size overflow".into()))?;
        let padded = unpadded.div_ceil(256) * 256;
        let size = u64::from(padded)
            .checked_mul(u64::from(height))
            .ok_or_else(|| RenderError::Readback("readback buffer size overflow".into()))?;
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
            label: Some("mp-rt-readback"),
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
                label: Some("mp-rt-readback-encoder"),
            });
        {
            let store = self.lock();
            let tex = store
                .textures
                .get(color_texture.index(), color_texture.generation())
                .ok_or_else(|| RenderError::Readback("render target texture missing".into()))?;
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded),
                        rows_per_image: Some(height),
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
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
        let mut pixels = Vec::with_capacity((unpadded * height) as usize);
        for row in 0..height {
            let start = (row * padded) as usize;
            pixels.extend_from_slice(&mapped[start..start + unpadded as usize]);
        }
        drop(mapped);
        buffer.unmap();
        Ok(pixels)
    }

    /// Render into a temporary offscreen `Rgba8UnormSrgb` target via [`crate::CommandList`]
    /// and return tightly packed RGBA8 bytes.
    pub fn capture_offscreen_rgba<F>(
        &mut self,
        width: u32,
        height: u32,
        record: F,
    ) -> Result<Vec<u8>, RenderError>
    where
        F: FnOnce(&mut Self, &mut crate::CommandList, crate::RenderTargetRef, crate::TextureFormat),
    {
        use crate::GpuBackend;
        let format = crate::TextureFormat::Rgba8UnormSrgb;
        let rt = self.create_render_target(&crate::RenderTargetDesc {
            label: "mp-backend-capture",
            width: width.max(1),
            height: height.max(1),
            color_format: format,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: false,
            copy_src: true,
        })?;
        let prev_surface = self.lock().surface_target;
        self.set_surface_target(Some(rt.id));
        let mut cmd = crate::CommandList::new();
        record(
            self,
            &mut cmd,
            crate::RenderTargetRef::Offscreen(rt.id),
            format,
        );
        let submit = self.submit(&cmd);
        let pixels = submit.and_then(|()| self.read_render_target_rgba(rt.id));
        self.set_surface_target(prev_surface);
        self.destroy_render_target(rt.id);
        pixels
    }
}

#[cfg(all(test, not(all(target_arch = "wasm32", target_os = "unknown"))))]
mod tests {
    use super::*;

    #[test]
    fn capture_offscreen_rgba_reads_back_exact_size_and_clear_color() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok(gpu) = GpuContext::request(&instance, None) else {
            return;
        };
        let pixels = capture_offscreen_rgba(&gpu, 2, 2, |_gpu, encoder, view, _format| {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("capture-test-clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 1.0,
                            g: 0.0,
                            b: 0.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        })
        .expect("offscreen capture should succeed");
        assert_eq!(pixels.len(), 2 * 2 * 4);
        assert_eq!(&pixels[0..4], &[255, 0, 0, 255]);
    }
}
