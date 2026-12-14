//! Surface-agnostic 2D renderer.
//!
//! [`Renderer2D`] owns the compiled pipeline, one bind group per texture slot,
//! and a **single reused GPU instance buffer**. It never creates a device or a
//! surface; the caller (a desktop window or [`crate::HeadlessRenderer`]) does
//! that through `mp_render` and hands in the encoder and target view.
//!
//! Texture slot `0` is always a 1x1 white texture so SDF quads (which sample no
//! atlas) can share the same pipeline and bind-group layout.

use crate::atlas::Texture2D;
use crate::batch::QuadBatch;
use crate::pipeline::{CameraView, QuadPipeline, ViewportRect, ViewportUniform};
use crate::quad::QuadInstance;
use crate::scissor::ScissorRect;
use crate::shader::DEFAULT_QUAD_SHADER;

/// One uploaded texture slot.
struct TextureSlot {
    view: wgpu::TextureView,
}

/// Draws instanced quads into a target view.
pub struct Renderer2D {
    pipeline: QuadPipeline,
    shader_source: String,
    format: wgpu::TextureFormat,
    textures: Vec<TextureSlot>,
    bind_groups: Vec<wgpu::BindGroup>,
    instance_buffer: wgpu::Buffer,
    instance_capacity: u64,
}

impl Renderer2D {
    /// Build a renderer for `format`. Slot `0` is a white texture.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Result<Self, String> {
        let pipeline = QuadPipeline::new(device, format, DEFAULT_QUAD_SHADER)?;
        let white = Texture2D::white(device, queue).map_err(|e| e.to_string())?;
        let mut renderer = Self {
            pipeline,
            shader_source: DEFAULT_QUAD_SHADER.to_owned(),
            format,
            textures: Vec::new(),
            bind_groups: Vec::new(),
            instance_buffer: create_instance_buffer(device, 0),
            instance_capacity: 0,
        };
        renderer.register_texture(device, &white.view);
        Ok(renderer)
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Register a texture view and return its slot id. Slot `0` is the white
    /// texture created by [`Renderer2D::new`].
    pub fn register_texture(&mut self, device: &wgpu::Device, view: &wgpu::TextureView) -> u32 {
        let id = self.textures.len() as u32;
        let bind_group = self.pipeline.create_bind_group(device, view);
        self.textures.push(TextureSlot { view: view.clone() });
        self.bind_groups.push(bind_group);
        id
    }

    /// Register or replace a texture at its authored slot, extending as needed.
    pub fn register_texture_at(
        &mut self,
        device: &wgpu::Device,
        slot: u32,
        view: &wgpu::TextureView,
    ) {
        while self.textures.len() <= slot as usize {
            self.register_texture(device, view);
        }
        self.replace_texture(device, slot, view);
    }

    /// Replace an existing texture slot after an asset hot reload.
    ///
    /// The bind group is rebuilt while all other slots keep their identities.
    /// Returns `false` when `slot` is not currently registered.
    pub fn replace_texture(
        &mut self,
        device: &wgpu::Device,
        slot: u32,
        view: &wgpu::TextureView,
    ) -> bool {
        let index = slot as usize;
        if index >= self.textures.len() {
            return false;
        }
        self.textures[index].view = view.clone();
        self.bind_groups[index] = self.pipeline.create_bind_group(device, view);
        true
    }

    /// Drop texture slots past `count` after a hot reload removed assets.
    ///
    /// Slot 0 is always kept. Shrinking the vectors also drops the old
    /// `wgpu::TextureView` and bind-group owners so they can be freed.
    pub fn truncate_textures(&mut self, count: usize) {
        let keep = count.max(1).min(self.textures.len());
        self.textures.truncate(keep);
        self.bind_groups.truncate(keep);
    }

    /// Replace the WGSL source. Returns `false` and keeps the previous pipeline
    /// when validation fails, which is what the preview's hot reload expects.
    pub fn set_shader(&mut self, device: &wgpu::Device, source: &str) -> bool {
        let pipeline = match QuadPipeline::new(device, self.format, source) {
            Ok(pipeline) => pipeline,
            Err(error) => {
                log::error!("shader reload rejected: {error}");
                return false;
            }
        };
        self.install_pipeline(device, pipeline);
        self.shader_source = source.to_owned();
        true
    }

    fn install_pipeline(&mut self, device: &wgpu::Device, pipeline: QuadPipeline) {
        let bind_groups: Vec<wgpu::BindGroup> = self
            .textures
            .iter()
            .map(|slot| pipeline.create_bind_group(device, &slot.view))
            .collect();
        self.pipeline = pipeline;
        self.bind_groups = bind_groups;
    }
    /// Replace only target-dependent state. Existing texture slot IDs remain valid.
    pub fn rebuild_for_format(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.format != format {
            let pipeline = QuadPipeline::new(device, format, &self.shader_source)?;
            self.install_pipeline(device, pipeline);
            self.format = format;
        }
        Ok(())
    }

    pub fn shader_source(&self) -> &str {
        &self.shader_source
    }

    /// Record one quad pass into `encoder`.
    ///
    /// The target has already been cleared by the caller, so the pass uses
    /// [`wgpu::LoadOp::Load`]. Quads are sorted in place and split into draws
    /// whenever the atlas or mode changes.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &mut QuadBatch,
    ) {
        self.render_scissored(
            device, queue, encoder, target, canvas, camera, viewport, batch, None,
        );
    }

    /// Record one quad pass clipped to `scissor`.
    ///
    /// A render pass has a single scissor state, so a caller that needs two
    /// different clip rectangles submits two batches.
    #[allow(clippy::too_many_arguments)]
    pub fn render_scissored(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &mut QuadBatch,
        scissor: Option<ScissorRect>,
    ) {
        self.render_scissored_at(
            device, queue, encoder, target, canvas, camera, viewport, batch, scissor, 0,
        );
    }

    /// Multiple passes in one submission must upload to disjoint ranges.
    /// Use the same camera for all ranges, and increase `first_instance` by
    /// each preceding batch's length. Screen-space flags isolate UI geometry.
    #[allow(clippy::too_many_arguments)]
    pub fn render_scissored_at(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &mut QuadBatch,
        scissor: Option<ScissorRect>,
        first_instance: u32,
    ) {
        if batch.is_empty() {
            return;
        }
        if scissor.is_some_and(|rect| rect.width == 0 || rect.height == 0) {
            return;
        }

        let uniform = ViewportUniform::new(canvas, camera);
        queue.write_buffer(
            &self.pipeline.viewport_buffer,
            0,
            bytemuck::bytes_of(&uniform),
        );

        batch.build();
        let bytes = bytemuck::cast_slice(batch.instances());
        let offset = u64::from(first_instance) * 160;
        self.ensure_instance_capacity(device, offset + bytes.len() as u64);
        queue.write_buffer(&self.instance_buffer, offset, bytes);
        let byte_len = bytes.len() as u64;

        let ranges = batch.draw_ranges();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mp-quad-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        if let Some(rect) = viewport {
            pass.set_viewport(rect.x, rect.y, rect.width, rect.height, 0.0, 1.0);
        }
        if let Some(rect) = scissor {
            pass.set_scissor_rect(rect.x, rect.y, rect.width, rect.height);
        }
        pass.set_pipeline(self.pipeline.pipeline());
        pass.set_vertex_buffer(0, self.instance_buffer.slice(offset..offset + byte_len));

        for range in ranges {
            let Some(slot) = self.bind_groups.get(range.atlas_id as usize) else {
                log::warn!(
                    "skipping draw: texture slot {} is not registered",
                    range.atlas_id
                );
                continue;
            };
            pass.set_bind_group(0, slot, &[]);
            pass.draw(0..6, range.start..range.start + range.count);
        }
    }

    fn ensure_instance_capacity(&mut self, device: &wgpu::Device, bytes: u64) {
        if bytes <= self.instance_capacity {
            return;
        }
        let capacity = bytes.next_power_of_two().max(160);
        self.instance_buffer = create_instance_buffer(device, capacity);
        self.instance_capacity = capacity;
    }
}

fn create_instance_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mp-quad-instances"),
        size: size.max(160),
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Convenience: build a [`QuadBatch`] from a slice of instances.
pub fn batch_from_slice(instances: &[QuadInstance]) -> QuadBatch {
    let mut batch = QuadBatch::with_capacity(instances.len());
    batch.extend(instances.iter().copied());
    batch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_from_slice_preserves_instances() {
        let quads = vec![
            QuadInstance::circle([0.0, 0.0], 1.0, [1.0; 4]),
            QuadInstance::circle([1.0, 1.0], 1.0, [1.0; 4]),
        ];
        let batch = batch_from_slice(&quads);
        assert_eq!(batch.len(), 2);
    }
}

#[test]
fn format_rebuild_retains_shader_and_texture_slots() {
    let h = crate::HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer2D::new(d, &h.gpu().queue, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    let view = r.textures[0].view.clone();
    let slot = r.register_texture(d, &view);
    let source = format!("{DEFAULT_QUAD_SHADER}\n// retained");
    assert!(r.set_shader(d, &source));
    r.rebuild_for_format(d, wgpu::TextureFormat::Rgba8Unorm)
        .unwrap();
    assert_eq!(r.shader_source(), source);
    assert_eq!(r.textures[slot as usize].view, view);
    assert_eq!(r.bind_groups.len(), r.textures.len());
    assert!(
        r.rebuild_for_format(d, wgpu::TextureFormat::Depth24Plus)
            .is_err()
    );
    assert_eq!(r.format(), wgpu::TextureFormat::Rgba8Unorm);
}

#[test]
fn matching_draw_keeps_pipeline_and_texture_bindings() {
    use mp_render::{FrameContext, RenderPipeline};
    let mut h = crate::HeadlessRenderer::new(8, 8).unwrap();
    let mut r = Renderer2D::new(
        &h.gpu().device,
        &h.gpu().queue,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    )
    .unwrap();
    let pipeline = r.pipeline.pipeline().clone();
    let binding = r.bind_groups[0].clone();
    h.render_with(mp_core::Color::BLACK, |gpu, encoder, view, _, batch| {
        crate::RenderPipeline2D::new(&mut r, batch, CameraView::default(), None).draw(
            &mut FrameContext {
                gpu,
                device: &gpu.device,
                queue: &gpu.queue,
                encoder,
                view,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                width: 8,
                height: 8,
                clear_this_pass: false,
                clear_color: mp_core::Color::BLACK,
            },
        );
    });
    assert_eq!(r.pipeline.pipeline(), &pipeline);
    assert_eq!(r.bind_groups[0], binding);
}
