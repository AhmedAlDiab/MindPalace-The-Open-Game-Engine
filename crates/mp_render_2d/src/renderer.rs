//! Surface-agnostic 2D renderer.
//!
//! [`Renderer2D`] owns the compiled pipeline, one bind group per texture slot,
//! and a **single reused GPU instance buffer**. It never creates a device or a
//! surface; the caller (a window, browser canvas, or native headless host) does
//! that through `mp_render` and hands in the encoder and target view.
//!
//! Texture slot `0` is always a 1x1 white texture so SDF quads (which sample no
//! atlas) can share the same pipeline and bind-group layout.

use std::collections::BTreeMap;

use crate::atlas::Texture2D;
use crate::batch::QuadBatch;
use crate::pipeline::{CameraView, QuadPipeline, ViewportRect, ViewportUniform};
use crate::quad::QuadInstance;
use crate::scissor::ScissorRect;
use crate::shader::DEFAULT_QUAD_SHADER;

/// One uploaded texture slot.
struct TextureSlot {
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
}

/// Draws instanced quads into a target view.
pub struct Renderer2D {
    pipeline: QuadPipeline,
    shader_source: String,
    format: wgpu::TextureFormat,
    slots: BTreeMap<u32, TextureSlot>,
    next_slot: u32,
    instance_buffer: wgpu::Buffer,
    instance_capacity: u64,
    viewport_buffer: wgpu::Buffer,
    viewport_capacity: u32,
    viewport_next: u32,
    viewport_stride: u64,
}

impl Renderer2D {
    /// Build a renderer for `format`. Slot `0` is a white texture.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Result<Self, String> {
        pollster::block_on(Self::new_async(device, queue, format))
    }

    /// Build and validate a renderer for `format`, including its white slot.
    pub async fn new_async(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Result<Self, String> {
        let pipeline = QuadPipeline::new_async(device, format, DEFAULT_QUAD_SHADER).await?;
        let white = Texture2D::white_async(device, queue)
            .await
            .map_err(|error| error.to_string())?;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let viewport_stride = align_up(
            core::mem::size_of::<ViewportUniform>() as u64,
            device.limits().min_uniform_buffer_offset_alignment as u64,
        );
        let viewport_capacity = 64_u32;
        let viewport_buffer =
            create_viewport_buffer(device, u64::from(viewport_capacity) * viewport_stride);
        let white_bind_group = pipeline.create_bind_group(device, &viewport_buffer, &white.view);
        let mut slots = BTreeMap::new();
        slots.insert(
            0,
            TextureSlot {
                view: white.view,
                bind_group: white_bind_group,
            },
        );
        let candidate = Self {
            pipeline,
            shader_source: DEFAULT_QUAD_SHADER.to_owned(),
            format,
            slots,
            next_slot: 1,
            instance_buffer: create_instance_buffer(device, 0),
            instance_capacity: 0,
            viewport_buffer,
            viewport_capacity,
            viewport_next: 0,
            viewport_stride,
        };
        let pending = scope.pop();
        if let Some(error) = pending.await {
            return Err(error.to_string());
        }
        Ok(candidate)
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Register a texture view and return its monotonic slot id. Slot `0` is
    /// the white texture created at initialization.
    pub fn register_texture(&mut self, device: &wgpu::Device, view: &wgpu::TextureView) -> u32 {
        let mut id = self.next_slot.max(1);
        while self.slots.contains_key(&id) {
            id = id.checked_add(1).expect("texture slot id exhausted");
        }
        self.next_slot = id.checked_add(1).expect("texture slot id exhausted");
        let bind_group = self
            .pipeline
            .create_bind_group(device, &self.viewport_buffer, view);
        self.slots.insert(
            id,
            TextureSlot {
                view: view.clone(),
                bind_group,
            },
        );
        id
    }

    /// Register or replace a texture at its authored slot without populating
    /// intervening gap slots. Slot `0` (white) cannot be overwritten.
    pub fn register_texture_at(
        &mut self,
        device: &wgpu::Device,
        slot: u32,
        view: &wgpu::TextureView,
    ) {
        if slot == 0 {
            log::warn!("ignoring register_texture_at for reserved white slot 0");
            return;
        }
        let bind_group = self
            .pipeline
            .create_bind_group(device, &self.viewport_buffer, view);
        self.slots.insert(
            slot,
            TextureSlot {
                view: view.clone(),
                bind_group,
            },
        );
        self.next_slot = self.next_slot.max(slot.saturating_add(1));
    }

    /// Replace an existing texture slot after an asset hot reload.
    ///
    /// The bind group is rebuilt while all other slots keep their identities.
    /// Returns `false` when `slot` is not currently registered or is slot `0`.
    pub fn replace_texture(
        &mut self,
        device: &wgpu::Device,
        slot: u32,
        view: &wgpu::TextureView,
    ) -> bool {
        if slot == 0 {
            return false;
        }
        let Some(entry) = self.slots.get_mut(&slot) else {
            return false;
        };
        entry.view = view.clone();
        entry.bind_group = self
            .pipeline
            .create_bind_group(device, &self.viewport_buffer, view);
        true
    }

    /// Remove a single registered texture slot (`slot > 0`).
    pub fn remove_texture(&mut self, slot: u32) -> bool {
        if slot == 0 {
            return false;
        }
        self.slots.remove(&slot).is_some()
    }

    /// Retain only slot `0` and slots for which `keep(slot)` returns `true`.
    ///
    /// Dropped entries release their `wgpu::TextureView` and bind-group owners
    /// without shifting or invalidating higher sparse slot IDs.
    pub fn retain_texture_slots<F: FnMut(u32) -> bool>(&mut self, mut keep: F) {
        self.slots.retain(|&slot, _| slot == 0 || keep(slot));
    }

    /// Whether `slot` is currently registered on this renderer.
    pub fn has_texture(&self, slot: u32) -> bool {
        self.slots.contains_key(&slot)
    }

    /// Drop texture slots `>= count.max(1)` after a hot reload removed assets.
    ///
    /// Slot 0 is always kept. Prefer [`Renderer2D::retain_texture_slots`] for
    /// sparse slot sets.
    pub fn truncate_textures(&mut self, count: usize) {
        let keep = count.max(1);
        self.retain_texture_slots(|slot| (slot as usize) < keep);
    }

    /// Replace the WGSL source. Returns `false` and keeps the previous pipeline
    /// when validation fails, which is what the preview's hot reload expects.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn set_shader(&mut self, device: &wgpu::Device, source: &str) -> bool {
        if let Err(error) = pollster::block_on(self.set_shader_async(device, source)) {
            log::error!("shader reload rejected: {error}");
            return false;
        }
        true
    }

    /// Replace the shader only after its pipeline and bindings validate.
    pub async fn set_shader_async(
        &mut self,
        device: &wgpu::Device,
        source: &str,
    ) -> Result<(), String> {
        let pipeline = QuadPipeline::new_async(device, self.format, source).await?;
        self.install_pipeline(device, pipeline).await?;
        self.shader_source = source.to_owned();
        Ok(())
    }

    async fn install_pipeline(
        &mut self,
        device: &wgpu::Device,
        pipeline: QuadPipeline,
    ) -> Result<(), String> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let viewport_buffer = &self.viewport_buffer;
        let bindings: Vec<_> = self
            .slots
            .values()
            .map(|slot| pipeline.create_bind_group(device, viewport_buffer, &slot.view))
            .collect();
        let pending = scope.pop();
        if let Some(error) = pending.await {
            return Err(error.to_string());
        }
        for (slot, bind_group) in self.slots.values_mut().zip(bindings) {
            slot.bind_group = bind_group;
        }
        self.pipeline = pipeline;
        Ok(())
    }

    /// Reset the per-pass viewport ring for a new submission. Call once at the
    /// start of each new frame after the previous frame's command buffer has
    /// been submitted; queue operations are ordered so reused slots are written
    /// only after earlier submissions execute, and capacity stays bounded by the
    /// maximum passes in one submission.
    pub fn begin_frame(&mut self) {
        self.viewport_next = 0;
    }

    /// Replace only target-dependent state. Existing texture slot IDs remain valid.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn rebuild_for_format(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        pollster::block_on(self.rebuild_for_format_async(device, format))
    }

    /// Validate the new format and slot bindings before replacing live state.
    pub async fn rebuild_for_format_async(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.format != format {
            let pipeline = QuadPipeline::new_async(device, format, &self.shader_source).await?;
            self.install_pipeline(device, pipeline).await?;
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
        let viewport_offset = self.alloc_viewport(device);
        queue.write_buffer(
            &self.viewport_buffer,
            viewport_offset,
            bytemuck::bytes_of(&uniform),
        );

        batch.build();
        let bytes = bytemuck::cast_slice(batch.instances());
        let offset = u64::from(first_instance) * core::mem::size_of::<QuadInstance>() as u64;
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

        let mut current_blend = None;
        for range in ranges {
            let Some(slot) = self.slots.get(&range.atlas_id) else {
                log::warn!(
                    "skipping draw: texture slot {} is not registered",
                    range.atlas_id
                );
                continue;
            };
            if current_blend != Some(range.blend) {
                pass.set_pipeline(self.pipeline.pipeline_for(range.blend));
                current_blend = Some(range.blend);
            }
            pass.set_bind_group(0, &slot.bind_group, &[viewport_offset as u32]);
            pass.draw(0..6, range.start..range.start + range.count);
        }
    }

    fn alloc_viewport(&mut self, device: &wgpu::Device) -> u64 {
        if self.viewport_next >= self.viewport_capacity {
            let capacity = self.viewport_capacity.saturating_mul(2).max(64);
            let buffer = create_viewport_buffer(device, u64::from(capacity) * self.viewport_stride);
            self.viewport_buffer = buffer;
            self.viewport_capacity = capacity;
            self.viewport_next = 0;
            let pipeline = &self.pipeline;
            let viewport_buffer = &self.viewport_buffer;
            for slot in self.slots.values_mut() {
                slot.bind_group = pipeline.create_bind_group(device, viewport_buffer, &slot.view);
            }
        }
        let offset = u64::from(self.viewport_next) * self.viewport_stride;
        self.viewport_next += 1;
        offset
    }

    fn ensure_instance_capacity(&mut self, device: &wgpu::Device, bytes: u64) {
        if bytes <= self.instance_capacity {
            return;
        }
        let capacity = bytes
            .next_power_of_two()
            .max(core::mem::size_of::<QuadInstance>() as u64);
        self.instance_buffer = create_instance_buffer(device, capacity);
        self.instance_capacity = capacity;
    }
}

fn align_up(value: u64, alignment: u64) -> u64 {
    let alignment = alignment.max(1);
    let rem = value % alignment;
    if rem == 0 {
        value
    } else {
        value + (alignment - rem)
    }
}

fn create_viewport_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mp-quad-viewports"),
        size: size.max(core::mem::size_of::<ViewportUniform>() as u64),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_instance_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mp-quad-instances"),
        size: size.max(core::mem::size_of::<QuadInstance>() as u64),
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

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    #[test]
    fn begin_frame_reuses_viewport_ring_slots() {
        let h = crate::HeadlessRenderer::new(8, 8).unwrap();
        let d = &h.gpu().device;
        let mut r =
            Renderer2D::new(d, &h.gpu().queue, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
        while r.viewport_next < r.viewport_capacity {
            let _ = r.alloc_viewport(d);
        }
        assert_eq!(r.viewport_capacity, 64);
        r.begin_frame();
        assert_eq!(r.viewport_next, 0);
        assert_eq!(r.alloc_viewport(d), 0);
        assert_eq!(r.viewport_capacity, 64);
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    #[test]
    fn pipeline_trait_draw_resets_viewport_ring() {
        use mp_render::{FrameContext, RenderPipeline};
        let mut h = crate::HeadlessRenderer::new(8, 8).unwrap();
        let mut r = Renderer2D::new(
            &h.gpu().device,
            &h.gpu().queue,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        )
        .unwrap();
        r.viewport_next = 7;
        let mut empty = QuadBatch::default();
        h.render_with(mp_core::Color::BLACK, |gpu, encoder, view, _, _| {
            crate::RenderPipeline2D::new(&mut r, &mut empty, CameraView::default(), None).draw(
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
        assert_eq!(r.viewport_next, 0);
    }
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[test]
fn format_rebuild_retains_shader_and_texture_slots() {
    let h = crate::HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer2D::new(d, &h.gpu().queue, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    let view = r.slots[&0].view.clone();
    let slot = r.register_texture(d, &view);
    let source = format!("{DEFAULT_QUAD_SHADER}\n// retained");
    assert!(r.set_shader(d, &source));
    r.rebuild_for_format(d, wgpu::TextureFormat::Rgba8Unorm)
        .unwrap();
    assert_eq!(r.shader_source(), source);
    assert_eq!(r.slots[&slot].view, view);
    assert!(r.has_texture(slot));
    let pipeline = r.pipeline.pipeline().clone();
    let white = r.slots[&0].bind_group.clone();
    let binding = r.slots[&slot].bind_group.clone();
    r.rebuild_for_format(d, r.format()).unwrap();
    assert!(
        r.rebuild_for_format(d, wgpu::TextureFormat::Depth24Plus)
            .is_err()
    );
    assert_eq!(r.format(), wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!(r.pipeline.pipeline(), &pipeline);
    assert_eq!(r.slots[&0].bind_group, white);
    assert_eq!(r.slots[&slot].bind_group, binding);
    assert_eq!(r.shader_source(), source);
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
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
    let binding = r.slots[&0].bind_group.clone();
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
    assert_eq!(r.slots[&0].bind_group, binding);
}
