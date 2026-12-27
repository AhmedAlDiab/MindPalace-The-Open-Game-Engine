//! Surface-agnostic 2D renderer recording into [`mp_render::CommandList`].
//!
//! [`Renderer2D`] is a concrete handle-based struct (never generic over the
//! backend) so WASM and Android APK binaries pay zero monomorphization bloat.
//! Both `instance_buffer` and `viewport_buffer` use per-frame append cursors
//! reset in [`Renderer2D::begin_frame`] so multiple passes in one GPU
//! submission never overwrite earlier passes' data.

use std::collections::BTreeMap;

use mp_render::{
    AsyncGpuBackend, BindGroupId, BufferDesc, BufferId, BufferUsage, ColorAttachmentDesc,
    CommandList, GpuBackend, RenderPassDesc, RenderTargetInfo, RenderTargetRef, Scissor,
    TextureFormat, TextureId, Viewport,
};

use crate::atlas::Texture2D;
use crate::batch::QuadBatch;
use crate::pipeline::{CameraView, QuadPipeline, ViewportRect, ViewportUniform};
use crate::quad::QuadInstance;
use crate::scissor::ScissorRect;
use crate::shader::DEFAULT_QUAD_SHADER;

const INITIAL_INSTANCE_COUNT: u64 = 256;
const INITIAL_VIEWPORT_CAPACITY: u32 = 64;

/// One registered texture slot.
struct TextureSlot {
    texture: TextureId,
    bind_group: BindGroupId,
}

/// Draws instanced quads into any [`RenderTargetRef`] through a [`CommandList`].
pub struct Renderer2D {
    pipeline: QuadPipeline,
    shader_source: String,
    format: TextureFormat,
    slots: BTreeMap<u32, TextureSlot>,
    next_slot: u32,
    white_texture: Texture2D,
    instance_buffer: BufferId,
    instance_capacity: u64,
    instance_next: u32,
    viewport_buffer: BufferId,
    viewport_capacity: u32,
    viewport_next: u32,
    viewport_stride: u64,
    deferred_buffers: Vec<BufferId>,
    deferred_bind_groups: Vec<BindGroupId>,
}

impl Renderer2D {
    /// Build a renderer for `format`. Slot `0` is a 1x1 white texture.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn new(backend: &mut impl AsyncGpuBackend, format: TextureFormat) -> Result<Self, String> {
        pollster::block_on(Self::new_async(backend, format))
    }

    /// Build and validate a renderer for `format`, including its white slot.
    pub async fn new_async(
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<Self, String> {
        let pipeline = QuadPipeline::new_async(backend, format, DEFAULT_QUAD_SHADER).await?;
        let white_texture = Texture2D::white_async(backend)
            .await
            .map_err(|error| error.to_string())?;
        let viewport_stride = align_up(
            core::mem::size_of::<ViewportUniform>() as u64,
            u64::from(backend.limits().min_uniform_buffer_offset_alignment),
        );
        let viewport_capacity = INITIAL_VIEWPORT_CAPACITY;
        let viewport_buffer =
            create_viewport_buffer(backend, u64::from(viewport_capacity) * viewport_stride)?;
        let instance_capacity =
            INITIAL_INSTANCE_COUNT * core::mem::size_of::<QuadInstance>() as u64;
        let instance_buffer = create_instance_buffer(backend, instance_capacity)?;
        let white_bind_group =
            pipeline.create_bind_group(backend, viewport_buffer, white_texture.id)?;
        let mut slots = BTreeMap::new();
        slots.insert(
            0,
            TextureSlot {
                texture: white_texture.id,
                bind_group: white_bind_group,
            },
        );
        Ok(Self {
            pipeline,
            shader_source: DEFAULT_QUAD_SHADER.to_owned(),
            format,
            slots,
            next_slot: 1,
            white_texture,
            instance_buffer,
            instance_capacity,
            instance_next: 0,
            viewport_buffer,
            viewport_capacity,
            viewport_next: 0,
            viewport_stride,
            deferred_buffers: Vec::new(),
            deferred_bind_groups: Vec::new(),
        })
    }

    /// Format.
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    /// Register a texture handle and return its monotonic slot id.
    pub fn register_texture(&mut self, backend: &mut dyn GpuBackend, texture: TextureId) -> u32 {
        let mut id = self.next_slot.max(1);
        while self.slots.contains_key(&id) {
            id = id.checked_add(1).expect("texture slot id exhausted");
        }
        self.next_slot = id.checked_add(1).expect("texture slot id exhausted");
        let bind_group = self
            .pipeline
            .create_bind_group(backend, self.viewport_buffer, texture)
            .expect("quad bind group creation");
        self.slots.insert(
            id,
            TextureSlot {
                texture,
                bind_group,
            },
        );
        id
    }

    /// Register an offscreen [`RenderTargetInfo`]'s color texture and return its slot id.
    pub fn register_render_target(
        &mut self,
        backend: &mut dyn GpuBackend,
        rt: &RenderTargetInfo,
    ) -> u32 {
        self.register_texture(backend, rt.color_texture)
    }

    /// Register or replace an offscreen render target at a specific slot (`slot > 0`).
    pub fn register_render_target_at(
        &mut self,
        backend: &mut dyn GpuBackend,
        slot: u32,
        rt: &RenderTargetInfo,
    ) {
        self.register_texture_at(backend, slot, rt.color_texture);
    }

    /// Register or replace a texture at its authored slot. Slot `0` (white) is reserved.
    pub fn register_texture_at(
        &mut self,
        backend: &mut dyn GpuBackend,
        slot: u32,
        texture: TextureId,
    ) {
        if slot == 0 {
            log::warn!("ignoring register_texture_at for reserved white slot 0");
            return;
        }
        let bind_group = self
            .pipeline
            .create_bind_group(backend, self.viewport_buffer, texture)
            .expect("quad bind group creation");
        if let Some(old) = self.slots.insert(
            slot,
            TextureSlot {
                texture,
                bind_group,
            },
        ) {
            backend.destroy_bind_group(old.bind_group);
        }
        self.next_slot = self.next_slot.max(slot.saturating_add(1));
    }

    /// Replace an existing texture slot after an asset hot reload.
    pub fn replace_texture(
        &mut self,
        backend: &mut dyn GpuBackend,
        slot: u32,
        texture: TextureId,
    ) -> bool {
        if slot == 0 {
            return false;
        }
        let Some(entry) = self.slots.get_mut(&slot) else {
            return false;
        };
        let next_bg = self
            .pipeline
            .create_bind_group(backend, self.viewport_buffer, texture)
            .expect("quad bind group creation");
        backend.destroy_bind_group(entry.bind_group);
        entry.texture = texture;
        entry.bind_group = next_bg;
        true
    }

    /// Remove a single registered texture slot (`slot > 0`).
    pub fn remove_texture(&mut self, backend: &mut dyn GpuBackend, slot: u32) -> bool {
        if slot == 0 {
            return false;
        }
        if let Some(old) = self.slots.remove(&slot) {
            backend.destroy_bind_group(old.bind_group);
            true
        } else {
            false
        }
    }

    /// Retain only slot `0` and slots where `keep(slot)` returns `true`.
    pub fn retain_texture_slots<F: FnMut(u32) -> bool>(
        &mut self,
        backend: &mut dyn GpuBackend,
        mut keep: F,
    ) {
        self.slots.retain(|&slot, entry| {
            let retain = slot == 0 || keep(slot);
            if !retain {
                backend.destroy_bind_group(entry.bind_group);
            }
            retain
        });
    }

    /// Return `true` if it has texture.
    pub fn has_texture(&self, slot: u32) -> bool {
        self.slots.contains_key(&slot)
    }

    /// Drop texture slots `>= count.max(1)`.
    pub fn truncate_textures(&mut self, backend: &mut dyn GpuBackend, count: usize) {
        let keep = count.max(1);
        self.retain_texture_slots(backend, |slot| (slot as usize) < keep);
    }

    /// Replace the WGSL source. Returns `false` and keeps the previous pipeline on failure.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn set_shader(&mut self, backend: &mut impl AsyncGpuBackend, source: &str) -> bool {
        if let Err(error) = pollster::block_on(self.set_shader_async(backend, source)) {
            log::error!("shader reload rejected: {error}");
            return false;
        }
        true
    }

    /// Replace the shader only after its pipeline and bindings validate.
    pub async fn set_shader_async(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        source: &str,
    ) -> Result<(), String> {
        let pipeline = QuadPipeline::new_async(backend, self.format, source).await?;
        self.install_pipeline(backend, pipeline)?;
        self.shader_source = source.to_owned();
        Ok(())
    }

    fn install_pipeline(
        &mut self,
        backend: &mut dyn GpuBackend,
        pipeline: QuadPipeline,
    ) -> Result<(), String> {
        let mut bindings = Vec::with_capacity(self.slots.len());
        for slot in self.slots.values() {
            match pipeline.create_bind_group(backend, self.viewport_buffer, slot.texture) {
                Ok(bg) => bindings.push(bg),
                Err(error) => {
                    for bg in bindings {
                        backend.destroy_bind_group(bg);
                    }
                    pipeline.destroy(backend);
                    return Err(error);
                }
            }
        }
        for (slot, bind_group) in self.slots.values_mut().zip(bindings) {
            backend.destroy_bind_group(slot.bind_group);
            slot.bind_group = bind_group;
        }
        let old = core::mem::replace(&mut self.pipeline, pipeline);
        old.destroy(backend);
        Ok(())
    }

    /// Reset per-frame viewport and instance append cursors for a new submission.
    pub fn begin_frame(&mut self) {
        self.viewport_next = 0;
        self.instance_next = 0;
    }

    /// Destroy any handles superseded during mid-frame growth in a prior submission.
    pub fn flush_deferred(&mut self, backend: &mut dyn GpuBackend) {
        for buf in self.deferred_buffers.drain(..) {
            backend.destroy_buffer(buf);
        }
        for bg in self.deferred_bind_groups.drain(..) {
            backend.destroy_bind_group(bg);
        }
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Rebuild for format.
    pub fn rebuild_for_format(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        pollster::block_on(self.rebuild_for_format_async(backend, format))
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Rebuild for format sync.
    pub fn rebuild_for_format_sync(
        &mut self,
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        if self.format != format {
            self.flush_deferred(backend);
            let pipeline = QuadPipeline::new_sync(backend, format, &self.shader_source)?;
            self.install_pipeline(backend, pipeline)?;
            self.format = format;
        }
        Ok(())
    }

    /// Validate the new format and slot bindings before replacing live state.
    pub async fn rebuild_for_format_async(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        if self.format != format {
            self.flush_deferred(backend);
            let pipeline = QuadPipeline::new_async(backend, format, &self.shader_source).await?;
            self.install_pipeline(backend, pipeline)?;
            self.format = format;
        }
        Ok(())
    }

    /// Shader source.
    pub fn shader_source(&self) -> &str {
        &self.shader_source
    }

    /// Record one quad pass into `cmd` at the current per-frame append cursor.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &mut QuadBatch,
    ) {
        self.record_scissored(backend, cmd, target, canvas, camera, viewport, batch, None);
    }

    /// Record one quad pass clipped to `scissor` at the current append cursor.
    #[allow(clippy::too_many_arguments)]
    pub fn record_scissored(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &mut QuadBatch,
        scissor: Option<ScissorRect>,
    ) {
        let base = self.instance_next;
        self.record_scissored_at(
            backend, cmd, target, canvas, camera, viewport, batch, scissor, base,
        );
    }

    /// Record one quad pass at `first_instance.max(self.instance_next)` so
    /// multiple passes in one command list never overwrite earlier uploads.
    #[allow(clippy::too_many_arguments)]
    pub fn record_scissored_at(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
        batch: &mut QuadBatch,
        scissor: Option<ScissorRect>,
        first_instance: u32,
    ) {
        if batch.is_empty() || scissor.is_some_and(|rect| rect.width == 0 || rect.height == 0) {
            return;
        }
        if self.instance_next == 0
            && self.viewport_next == 0
            && (!self.deferred_buffers.is_empty() || !self.deferred_bind_groups.is_empty())
        {
            self.flush_deferred(backend);
        }

        let uniform = ViewportUniform::new(canvas, camera);
        let viewport_offset = self.alloc_viewport(backend);
        cmd.upload_buffer(
            self.viewport_buffer,
            viewport_offset,
            bytemuck::bytes_of(&uniform),
        );

        batch.build();
        let bytes = bytemuck::cast_slice(batch.instances());
        let base = first_instance.max(self.instance_next);
        let inst_size = core::mem::size_of::<QuadInstance>() as u64;
        let offset = u64::from(base) * inst_size;
        let byte_len = bytes.len() as u64;
        self.ensure_instance_capacity(backend, offset + byte_len);
        cmd.upload_buffer(self.instance_buffer, offset, bytes);
        self.instance_next = base.saturating_add(batch.len() as u32);

        let ranges = batch.draw_ranges();
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "mp-quad-pass",
            color: Some(ColorAttachmentDesc::load(target)),
            depth_stencil: None,
        });
        if let Some(rect) = viewport {
            pass.set_viewport(Viewport {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
                min_depth: 0.0,
                max_depth: 1.0,
            });
        }
        if let Some(rect) = scissor {
            pass.set_scissor(Scissor {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
            });
        }
        pass.set_pipeline(self.pipeline.pipeline());
        pass.set_vertex_buffer(0, self.instance_buffer, offset, byte_len);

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
            pass.set_bind_group(0, slot.bind_group, &[viewport_offset as u32]);
            pass.draw(0..6, range.start..range.start + range.count);
        }
    }

    /// Destroy.
    pub fn destroy(mut self, backend: &mut dyn GpuBackend) {
        self.flush_deferred(backend);
        for slot in self.slots.into_values() {
            backend.destroy_bind_group(slot.bind_group);
        }
        backend.destroy_buffer(self.instance_buffer);
        backend.destroy_buffer(self.viewport_buffer);
        self.white_texture.destroy(backend);
        self.pipeline.destroy(backend);
    }

    fn alloc_viewport(&mut self, backend: &mut dyn GpuBackend) -> u64 {
        if self.viewport_next >= self.viewport_capacity {
            let capacity = self.viewport_capacity.saturating_mul(2).max(64);
            let buffer =
                create_viewport_buffer(backend, u64::from(capacity) * self.viewport_stride)
                    .expect("viewport ring buffer creation");
            let old = core::mem::replace(&mut self.viewport_buffer, buffer);
            self.deferred_buffers.push(old);
            self.viewport_capacity = capacity;
            self.viewport_next = 0;
            for slot in self.slots.values_mut() {
                let next_bg = self
                    .pipeline
                    .create_bind_group(backend, self.viewport_buffer, slot.texture)
                    .expect("quad bind group rebuild");
                let old_bg = core::mem::replace(&mut slot.bind_group, next_bg);
                self.deferred_bind_groups.push(old_bg);
            }
        }
        let offset = u64::from(self.viewport_next) * self.viewport_stride;
        self.viewport_next += 1;
        offset
    }

    fn ensure_instance_capacity(&mut self, backend: &mut dyn GpuBackend, bytes: u64) {
        if bytes <= self.instance_capacity {
            return;
        }
        let capacity = bytes
            .next_power_of_two()
            .max(core::mem::size_of::<QuadInstance>() as u64);
        let next = create_instance_buffer(backend, capacity).expect("instance buffer growth");
        let old = core::mem::replace(&mut self.instance_buffer, next);
        self.deferred_buffers.push(old);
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

fn create_viewport_buffer(backend: &mut dyn GpuBackend, size: u64) -> Result<BufferId, String> {
    backend
        .create_buffer(&BufferDesc {
            label: "mp-quad-viewports",
            size: size.max(core::mem::size_of::<ViewportUniform>() as u64),
            usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
        })
        .map_err(|e| e.to_string())
}

fn create_instance_buffer(backend: &mut dyn GpuBackend, size: u64) -> Result<BufferId, String> {
    backend
        .create_buffer(&BufferDesc {
            label: "mp-quad-instances",
            size: size.max(core::mem::size_of::<QuadInstance>() as u64),
            usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
        })
        .map_err(|e| e.to_string())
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
    use mp_render::HeadlessRecorderBackend;

    #[test]
    fn batch_from_slice_preserves_instances() {
        let quads = vec![
            QuadInstance::circle([0.0, 0.0], 1.0, [1.0; 4]),
            QuadInstance::circle([1.0, 1.0], 1.0, [1.0; 4]),
        ];
        let batch = batch_from_slice(&quads);
        assert_eq!(batch.len(), 2);
    }

    #[test]
    fn begin_frame_reuses_viewport_ring_and_instance_cursor() {
        let mut backend = HeadlessRecorderBackend::new();
        let mut r = Renderer2D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();
        while r.viewport_next < r.viewport_capacity {
            let _ = r.alloc_viewport(&mut backend);
        }
        assert_eq!(r.viewport_capacity, 64);
        r.instance_next = 12;
        r.begin_frame();
        assert_eq!(r.viewport_next, 0);
        assert_eq!(r.instance_next, 0);
        assert_eq!(r.alloc_viewport(&mut backend), 0);
        assert_eq!(r.viewport_capacity, 64);
    }

    #[test]
    fn format_rebuild_retains_shader_and_texture_slots_without_leaks() {
        let mut backend = HeadlessRecorderBackend::new();
        let mut r = Renderer2D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();
        let white_id = r.white_texture.id;
        let slot = r.register_texture(&mut backend, white_id);
        let source = format!("{DEFAULT_QUAD_SHADER}\n// retained");
        assert!(r.set_shader(&mut backend, &source));
        let bgs_before = backend.live_bind_groups();
        let pipes_before = backend.live_pipelines();
        r.rebuild_for_format(&mut backend, TextureFormat::Rgba8Unorm)
            .unwrap();
        assert_eq!(backend.live_bind_groups(), bgs_before);
        assert_eq!(backend.live_pipelines(), pipes_before);
        assert_eq!(r.shader_source(), source);
        assert!(r.has_texture(slot));
        assert!(
            r.rebuild_for_format(&mut backend, TextureFormat::Depth24Plus)
                .is_err()
        );
        assert_eq!(r.format(), TextureFormat::Rgba8Unorm);
    }
}
