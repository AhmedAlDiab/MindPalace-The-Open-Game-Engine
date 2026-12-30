//! Pure-CPU headless recorder backend for GPU-free CI pass/draw assertions.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};

use mp_core::Color;

use crate::RenderError;
use crate::backend::{AsyncGpuBackend, GpuBackend};
use crate::command_list::{CommandList, DrawCmd, MAX_DYNAMIC_OFFSETS, RecordedPass};
use crate::handles::{
    BindGroupId, BindGroupLayoutId, BufferId, PipelineId, RenderTargetId, RenderTargetRef,
    SamplerId, SlotArena, TextureId,
};
use crate::types::{
    BackendLimits, BindGroupEntryDesc, BindGroupLayoutEntryDesc, BufferDesc,
    DepthStencilAttachmentDesc, FormatFeatures, IndexFormat, LoadOp, PipelineDesc,
    RenderTargetDesc, RenderTargetInfo, SamplerDesc, Scissor, StoreOp, TextureDesc, TextureFormat,
    Viewport,
};

/// One recorded buffer upload inside a [`RecordedFrame`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedUpload {
    /// Buffer.
    pub buffer: BufferId,
    /// Dst offset.
    pub dst_offset: u64,
    /// Byte length.
    pub byte_len: usize,
}

/// Kind of draw call recorded in a [`RecordedDraw`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordedDrawKind {
    /// Draw variant.
    Draw {
        /// Vertices.
        vertices: std::ops::Range<u32>,
        /// Instances.
        instances: std::ops::Range<u32>,
    },
    /// Draw indexed variant.
    DrawIndexed {
        /// Indices.
        indices: std::ops::Range<u32>,
        /// Base vertex.
        base_vertex: i32,
        /// Instances.
        instances: std::ops::Range<u32>,
    },
}

/// Bound group snapshot attached to a [`RecordedDraw`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordedBindGroup {
    /// Group.
    pub group: BindGroupId,
    /// Dynamic offsets.
    pub dynamic_offsets: [u32; MAX_DYNAMIC_OFFSETS],
    /// Dynamic offset count.
    pub dynamic_offset_count: u8,
}

/// One recorded draw call with full bound state snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedDraw {
    /// Pipeline.
    pub pipeline: Option<PipelineId>,
    /// Pipeline label.
    pub pipeline_label: String,
    /// Bind groups.
    pub bind_groups: [Option<RecordedBindGroup>; 4],
    /// Vertex buffers.
    pub vertex_buffers: [Option<(BufferId, u64, u64)>; 2],
    /// Index buffer.
    pub index_buffer: Option<(BufferId, u64, u64, IndexFormat)>,
    /// Stencil reference.
    pub stencil_ref: u32,
    /// Kind.
    pub kind: RecordedDrawKind,
}

/// Trace of one executed render pass.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedPassTrace {
    /// Label.
    pub label: &'static str,
    /// Target.
    pub target: Option<RenderTargetRef>,
    /// Resolve target.
    pub resolve_target: Option<RenderTargetRef>,
    /// Color load.
    pub color_load: Option<LoadOp<Color>>,
    /// Color store.
    pub color_store: Option<StoreOp>,
    /// Depth stencil.
    pub depth_stencil: Option<DepthStencilAttachmentDesc>,
    /// Viewport.
    pub viewport: Option<Viewport>,
    /// Scissor.
    pub scissor: Option<Scissor>,
    /// Draws.
    pub draws: Vec<RecordedDraw>,
}

/// Complete trace of one submitted frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordedFrame {
    /// Uploads.
    pub uploads: Vec<RecordedUpload>,
    /// Passes.
    pub passes: Vec<RecordedPassTrace>,
}

struct HeadlessTargetEntry {
    info: RenderTargetInfo,
    readable_by_shader: bool,
}

/// GPU-free [`GpuBackend`] stub that validates handles and records exact pass/draw order.
pub struct HeadlessRecorderBackend {
    arena_id: NonZeroU32,
    limits: BackendLimits,
    format_features: BTreeMap<TextureFormat, FormatFeatures>,
    buffers: SlotArena<u64>,
    textures: SlotArena<(u32, u32, TextureFormat)>,
    samplers: SlotArena<()>,
    bgls: SlotArena<()>,
    bind_groups: SlotArena<()>,
    pipelines: SlotArena<String>,
    targets: SlotArena<HeadlessTargetEntry>,
    frames: Vec<RecordedFrame>,
    recording: bool,
    depth_failed: AtomicBool,
    fail_format: Option<TextureFormat>,
}

impl Default for HeadlessRecorderBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadlessRecorderBackend {
    /// Create a new instance.
    pub fn new() -> Self {
        let arena_id = crate::handles::next_arena_id();
        Self {
            arena_id,
            limits: BackendLimits::default(),
            format_features: BTreeMap::new(),
            buffers: SlotArena::with_arena(arena_id),
            textures: SlotArena::with_arena(arena_id),
            samplers: SlotArena::with_arena(arena_id),
            bgls: SlotArena::with_arena(arena_id),
            bind_groups: SlotArena::with_arena(arena_id),
            pipelines: SlotArena::with_arena(arena_id),
            targets: SlotArena::with_arena(arena_id),
            frames: Vec::new(),
            recording: true,
            depth_failed: AtomicBool::new(false),
            fail_format: None,
        }
    }

    /// Set limits.
    pub fn set_limits(&mut self, limits: BackendLimits) {
        self.limits = limits;
    }

    /// Set format features.
    pub fn set_format_features(&mut self, format: TextureFormat, features: FormatFeatures) {
        self.format_features.insert(format, features);
    }

    /// Set fail format.
    pub fn set_fail_format(&mut self, format: Option<TextureFormat>) {
        self.fail_format = format;
    }

    /// Set recording.
    pub fn set_recording(&mut self, enabled: bool) {
        self.recording = enabled;
    }

    /// Frames.
    pub fn frames(&self) -> &[RecordedFrame] {
        &self.frames
    }

    /// Last frame.
    pub fn last_frame(&self) -> Option<&RecordedFrame> {
        self.frames.last()
    }

    /// Clear frames.
    pub fn clear_frames(&mut self) {
        self.frames.clear();
    }

    /// Live buffers.
    pub fn live_buffers(&self) -> usize {
        self.buffers.live_count()
    }
    /// Live textures.
    pub fn live_textures(&self) -> usize {
        self.textures.live_count()
    }
    /// Live samplers.
    pub fn live_samplers(&self) -> usize {
        self.samplers.live_count()
    }
    /// Live bind group layouts.
    pub fn live_bind_group_layouts(&self) -> usize {
        self.bgls.live_count()
    }
    /// Live bind groups.
    pub fn live_bind_groups(&self) -> usize {
        self.bind_groups.live_count()
    }
    /// Live pipelines.
    pub fn live_pipelines(&self) -> usize {
        self.pipelines.live_count()
    }
    /// Live render targets.
    pub fn live_render_targets(&self) -> usize {
        self.targets.live_count()
    }

    pub(crate) fn record_pass(
        &self,
        list: &CommandList,
        pass: &RecordedPass,
    ) -> Result<RecordedPassTrace, RenderError> {
        if let Some(color) = pass.desc.color {
            for target_ref in [Some(color.target), color.resolve_target]
                .into_iter()
                .flatten()
            {
                if let RenderTargetRef::Offscreen(rt_id) = target_ref {
                    let entry = self
                        .targets
                        .get(rt_id.arena(), rt_id.index(), rt_id.generation())
                        .ok_or_else(|| RenderError::Readback("offscreen target invalid".into()))?;
                    let ct = entry.info.color_texture;
                    self.textures
                        .get(ct.arena(), ct.index(), ct.generation())
                        .ok_or_else(|| {
                            RenderError::Readback("offscreen color texture missing".into())
                        })?;
                }
            }
        }
        if let Some(ds) = pass.desc.depth_stencil {
            self.textures
                .get(
                    ds.texture.arena(),
                    ds.texture.index(),
                    ds.texture.generation(),
                )
                .ok_or_else(|| {
                    RenderError::Readback("invalid depth stencil texture handle".into())
                })?;
        }
        let mut viewport = None;
        let mut scissor = None;
        let mut pipeline: Option<PipelineId> = None;
        let mut pipeline_label = String::new();
        let mut bind_groups: [Option<RecordedBindGroup>; 4] = [None; 4];
        let mut vertex_buffers: [Option<(BufferId, u64, u64)>; 2] = [None; 2];
        let mut index_buffer = None;
        let mut stencil_ref = 0;
        let mut draws = Vec::new();
        for cmd in list.pass_cmds(pass) {
            match *cmd {
                DrawCmd::SetViewport(v) => viewport = Some(v),
                DrawCmd::SetScissor(s) => scissor = Some(s),
                DrawCmd::SetPipeline(id) => {
                    let label = self
                        .pipelines
                        .get(id.arena(), id.index(), id.generation())
                        .ok_or_else(|| RenderError::Readback("invalid pipeline handle".into()))?;
                    pipeline = Some(id);
                    pipeline_label = label.clone();
                }
                DrawCmd::SetStencilReference(r) => stencil_ref = r,
                DrawCmd::SetBindGroup {
                    slot,
                    group,
                    dynamic_offsets,
                    dynamic_offset_count,
                } => {
                    self.bind_groups
                        .get(group.arena(), group.index(), group.generation())
                        .ok_or_else(|| RenderError::Readback("invalid bind group handle".into()))?;
                    if let Some(dst) = bind_groups.get_mut(slot as usize) {
                        *dst = Some(RecordedBindGroup {
                            group,
                            dynamic_offsets,
                            dynamic_offset_count,
                        });
                    }
                }
                DrawCmd::SetVertexBuffer {
                    slot,
                    buffer,
                    offset,
                    size,
                } => {
                    let buf_size = *self
                        .buffers
                        .get(buffer.arena(), buffer.index(), buffer.generation())
                        .ok_or_else(|| {
                            RenderError::Readback("invalid vertex buffer handle".into())
                        })?;
                    if offset.checked_add(size).is_none_or(|end| end > buf_size) {
                        return Err(RenderError::Readback(
                            "vertex buffer slice out of bounds".into(),
                        ));
                    }
                    if let Some(dst) = vertex_buffers.get_mut(slot as usize) {
                        *dst = Some((buffer, offset, size));
                    }
                }
                DrawCmd::SetIndexBuffer {
                    buffer,
                    offset,
                    size,
                    format,
                } => {
                    let buf_size = *self
                        .buffers
                        .get(buffer.arena(), buffer.index(), buffer.generation())
                        .ok_or_else(|| {
                            RenderError::Readback("invalid index buffer handle".into())
                        })?;
                    if offset.checked_add(size).is_none_or(|end| end > buf_size) {
                        return Err(RenderError::Readback(
                            "index buffer slice out of bounds".into(),
                        ));
                    }
                    index_buffer = Some((buffer, offset, size, format));
                }
                DrawCmd::Draw {
                    vertices_start,
                    vertices_end,
                    instances_start,
                    instances_end,
                } => draws.push(RecordedDraw {
                    pipeline,
                    pipeline_label: pipeline_label.clone(),
                    bind_groups,
                    vertex_buffers,
                    index_buffer,
                    stencil_ref,
                    kind: RecordedDrawKind::Draw {
                        vertices: vertices_start..vertices_end,
                        instances: instances_start..instances_end,
                    },
                }),
                DrawCmd::DrawIndexed {
                    indices_start,
                    indices_end,
                    base_vertex,
                    instances_start,
                    instances_end,
                } => draws.push(RecordedDraw {
                    pipeline,
                    pipeline_label: pipeline_label.clone(),
                    bind_groups,
                    vertex_buffers,
                    index_buffer,
                    stencil_ref,
                    kind: RecordedDrawKind::DrawIndexed {
                        indices: indices_start..indices_end,
                        base_vertex,
                        instances: instances_start..instances_end,
                    },
                }),
            }
        }
        Ok(RecordedPassTrace {
            label: pass.desc.label,
            target: pass.desc.color.map(|c| c.target),
            resolve_target: pass.desc.color.and_then(|c| c.resolve_target),
            color_load: pass.desc.color.map(|c| c.load),
            color_store: pass.desc.color.map(|c| c.store),
            depth_stencil: pass.desc.depth_stencil,
            viewport,
            scissor,
            draws,
        })
    }
}

impl GpuBackend for HeadlessRecorderBackend {
    fn limits(&self) -> BackendLimits {
        self.limits
    }

    fn format_features(&self, format: TextureFormat) -> FormatFeatures {
        self.format_features
            .get(&format)
            .copied()
            .unwrap_or_default()
    }

    fn create_buffer(&mut self, desc: &BufferDesc<'_>) -> Result<BufferId, RenderError> {
        if desc.size > self.limits.max_buffer_size {
            return Err(RenderError::Readback("buffer exceeds backend limit".into()));
        }
        let (i, g) = self.buffers.insert(desc.size);
        Ok(BufferId::new(self.arena_id, i, g))
    }

    fn destroy_buffer(&mut self, id: BufferId) {
        self.buffers.remove(id.arena(), id.index(), id.generation());
    }

    fn write_buffer_immediate(
        &self,
        id: BufferId,
        offset: u64,
        data: &[u8],
    ) -> Result<(), RenderError> {
        let buf_size = *self
            .buffers
            .get(id.arena(), id.index(), id.generation())
            .ok_or_else(|| RenderError::Readback("invalid buffer handle".into()))?;
        if offset
            .checked_add(data.len() as u64)
            .is_none_or(|end| end > buf_size)
        {
            return Err(RenderError::Readback("buffer write out of bounds".into()));
        }
        Ok(())
    }

    fn create_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        let max_dim = self.limits.max_texture_dimension_2d;
        if desc.width == 0 || desc.height == 0 || desc.width.max(desc.height) > max_dim {
            return Err(RenderError::Readback(format!(
                "invalid texture {}x{} (device limit {max_dim})",
                desc.width, desc.height
            )));
        }
        let (i, g) = self.textures.insert((desc.width, desc.height, desc.format));
        Ok(TextureId::new(self.arena_id, i, g))
    }

    fn destroy_texture(&mut self, id: TextureId) {
        self.textures
            .remove(id.arena(), id.index(), id.generation());
    }

    fn write_texture(
        &self,
        id: TextureId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError> {
        let &(tex_w, tex_h, format) = self
            .textures
            .get(id.arena(), id.index(), id.generation())
            .ok_or_else(|| RenderError::Readback("invalid texture handle".into()))?;
        if width == 0 || height == 0 || width > tex_w || height > tex_h {
            return Err(RenderError::Readback(format!(
                "texture write {width}x{height} out of bounds for {tex_w}x{tex_h}"
            )));
        }
        let (_bpr, expected) = crate::backend_wgpu::packed_texture_layout(format, width, height)?;
        if rgba.len() != expected {
            return Err(RenderError::Readback(format!(
                "texture write byte length mismatch: got {}, expected {expected}",
                rgba.len()
            )));
        }
        Ok(())
    }

    fn write_texture_mip(
        &self,
        id: TextureId,
        _mip_level: u32,
        _width: u32,
        _height: u32,
        _bytes_per_row: u32,
        _data: &[u8],
    ) -> Result<(), RenderError> {
        self.textures
            .get(id.arena(), id.index(), id.generation())
            .ok_or_else(|| RenderError::Readback("invalid texture handle".into()))?;
        Ok(())
    }

    fn create_sampler(&mut self, _desc: &SamplerDesc<'_>) -> Result<SamplerId, RenderError> {
        let (i, g) = self.samplers.insert(());
        Ok(SamplerId::new(self.arena_id, i, g))
    }

    fn destroy_sampler(&mut self, id: SamplerId) {
        self.samplers
            .remove(id.arena(), id.index(), id.generation());
    }

    fn create_bind_group_layout(
        &mut self,
        _label: &str,
        _entries: &[BindGroupLayoutEntryDesc],
    ) -> Result<BindGroupLayoutId, RenderError> {
        let (i, g) = self.bgls.insert(());
        Ok(BindGroupLayoutId::new(self.arena_id, i, g))
    }

    fn destroy_bind_group_layout(&mut self, id: BindGroupLayoutId) {
        self.bgls.remove(id.arena(), id.index(), id.generation());
    }

    fn create_bind_group(
        &mut self,
        _label: &str,
        layout: BindGroupLayoutId,
        entries: &[BindGroupEntryDesc],
    ) -> Result<BindGroupId, RenderError> {
        self.bgls
            .get(layout.arena(), layout.index(), layout.generation())
            .ok_or_else(|| RenderError::Readback("invalid bind group layout handle".into()))?;
        for entry in entries {
            match *entry {
                BindGroupEntryDesc::Buffer { buffer, .. } => {
                    self.buffers
                        .get(buffer.arena(), buffer.index(), buffer.generation())
                        .ok_or_else(|| {
                            RenderError::Readback("invalid buffer in bind group".into())
                        })?;
                }
                BindGroupEntryDesc::Texture { texture, .. } => {
                    self.textures
                        .get(texture.arena(), texture.index(), texture.generation())
                        .ok_or_else(|| {
                            RenderError::Readback("invalid texture in bind group".into())
                        })?;
                }
                BindGroupEntryDesc::Sampler { sampler, .. } => {
                    self.samplers
                        .get(sampler.arena(), sampler.index(), sampler.generation())
                        .ok_or_else(|| {
                            RenderError::Readback("invalid sampler in bind group".into())
                        })?;
                }
            }
        }
        let (i, g) = self.bind_groups.insert(());
        Ok(BindGroupId::new(self.arena_id, i, g))
    }

    fn destroy_bind_group(&mut self, id: BindGroupId) {
        self.bind_groups
            .remove(id.arena(), id.index(), id.generation());
    }

    fn create_pipeline(&mut self, desc: &PipelineDesc<'_>) -> Result<PipelineId, RenderError> {
        for &layout in desc.bind_group_layouts {
            self.bgls
                .get(layout.arena(), layout.index(), layout.generation())
                .ok_or_else(|| RenderError::Shader("invalid bind group layout handle".into()))?;
        }
        if let Some(color_format) = desc.color_format {
            if self.fail_format == Some(color_format) || color_format.is_depth_stencil() {
                return Err(RenderError::Shader(format!(
                    "unsupported color format {color_format:?}"
                )));
            }
            let features = self.format_features(color_format);
            if desc.sample_count == 4 && !features.sample_count_4 {
                return Err(RenderError::Shader(format!(
                    "unsupported sample_count 4 for {color_format:?}"
                )));
            }
        } else if desc.depth_stencil.is_none() {
            return Err(RenderError::Shader(
                "depth-only pipeline requires depth_stencil state".into(),
            ));
        }
        if desc.sample_count != 1 && desc.sample_count != 4 {
            return Err(RenderError::Shader(format!(
                "unsupported sample_count {}",
                desc.sample_count
            )));
        }
        let (i, g) = self.pipelines.insert(desc.label.to_owned());
        Ok(PipelineId::new(self.arena_id, i, g))
    }

    fn destroy_pipeline(&mut self, id: PipelineId) {
        self.pipelines
            .remove(id.arena(), id.index(), id.generation());
    }

    fn create_render_target(
        &mut self,
        desc: &RenderTargetDesc<'_>,
    ) -> Result<RenderTargetInfo, RenderError> {
        let color_texture = self.create_texture(&TextureDesc {
            label: desc.label,
            width: desc.width.max(1),
            height: desc.height.max(1),
            format: desc.color_format,
            usage: crate::TextureUsage::RENDER_ATTACHMENT,
            sample_count: desc.sample_count.max(1),
        })?;
        let depth_texture = match desc.depth_format {
            Some(df) => Some(self.create_texture(&TextureDesc {
                label: desc.label,
                width: desc.width.max(1),
                height: desc.height.max(1),
                format: df,
                usage: crate::TextureUsage::RENDER_ATTACHMENT,
                sample_count: desc.sample_count.max(1),
            })?),
            None => None,
        };
        let placeholder_id = RenderTargetId::new(self.arena_id, 0, NonZeroU32::MIN);
        let (i, g) = self.targets.insert(HeadlessTargetEntry {
            info: RenderTargetInfo {
                id: placeholder_id,
                color_texture,
                depth_texture,
                width: desc.width.max(1),
                height: desc.height.max(1),
                color_format: desc.color_format,
                depth_format: desc.depth_format,
                sample_count: desc.sample_count.max(1),
            },
            readable_by_shader: desc.readable_by_shader,
        });
        let id = RenderTargetId::new(self.arena_id, i, g);
        if let Some(slot) = self.targets.get_mut(self.arena_id, i, g) {
            slot.info.id = id;
        }
        Ok(RenderTargetInfo {
            id,
            color_texture,
            depth_texture,
            width: desc.width.max(1),
            height: desc.height.max(1),
            color_format: desc.color_format,
            depth_format: desc.depth_format,
            sample_count: desc.sample_count.max(1),
        })
    }

    fn destroy_render_target(&mut self, id: RenderTargetId) {
        if let Some(entry) = self.targets.remove(id.arena(), id.index(), id.generation()) {
            self.destroy_texture(entry.info.color_texture);
            if let Some(dt) = entry.info.depth_texture {
                self.destroy_texture(dt);
            }
        }
    }

    fn render_target_info(&self, id: RenderTargetId) -> Option<RenderTargetInfo> {
        self.targets
            .get(id.arena(), id.index(), id.generation())
            .map(|e| e.info)
    }

    fn render_target_is_readable(&self, id: RenderTargetId) -> bool {
        self.targets
            .get(id.arena(), id.index(), id.generation())
            .is_some_and(|e| e.readable_by_shader)
    }

    fn validate_wgsl(&self, _label: &str, wgsl: &str) -> Result<(), RenderError> {
        if wgsl.trim().is_empty() {
            return Err(RenderError::Shader("empty WGSL source".into()));
        }
        Ok(())
    }

    fn submit(&mut self, list: &CommandList) -> Result<(), RenderError> {
        for u in list.uploads() {
            self.buffers
                .get(u.buffer.arena(), u.buffer.index(), u.buffer.generation())
                .ok_or_else(|| RenderError::Readback("invalid buffer handle in upload".into()))?;
        }
        let mut passes = if self.recording {
            Vec::with_capacity(list.passes().len())
        } else {
            Vec::new()
        };
        for p in list.passes() {
            let trace = self.record_pass(list, p)?;
            if self.recording {
                passes.push(trace);
            }
        }
        if self.recording {
            let uploads = list
                .uploads()
                .iter()
                .map(|u| RecordedUpload {
                    buffer: u.buffer,
                    dst_offset: u.dst_offset,
                    byte_len: u.data_len as usize,
                })
                .collect();
            self.frames.push(RecordedFrame { uploads, passes });
        }
        Ok(())
    }

    fn mark_depth_failed(&self) {
        self.depth_failed.store(true, Ordering::Relaxed);
    }

    fn take_depth_failed(&self) -> bool {
        self.depth_failed.swap(false, Ordering::Relaxed)
    }
}

impl AsyncGpuBackend for HeadlessRecorderBackend {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{BufferUsage, TextureUsage};

    #[test]
    fn write_buffer_immediate_checks_bounds() {
        let mut backend = HeadlessRecorderBackend::new();
        let buf = backend
            .create_buffer(&BufferDesc {
                label: "b",
                size: 8,
                usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
            })
            .unwrap();
        assert!(backend.write_buffer_immediate(buf, 0, &[0u8; 8]).is_ok());
        assert!(backend.write_buffer_immediate(buf, 4, &[0u8; 5]).is_err());
        assert!(
            backend
                .write_buffer_immediate(buf, u64::MAX, &[0u8; 1])
                .is_err()
        );
    }

    #[test]
    fn write_texture_validates_byte_length() {
        let mut backend = HeadlessRecorderBackend::new();
        let tex = backend
            .create_texture(&TextureDesc {
                label: "t",
                width: 2,
                height: 2,
                format: TextureFormat::Rgba8UnormSrgb,
                usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
                sample_count: 1,
            })
            .unwrap();
        assert!(backend.write_texture(tex, 2, 2, &[0u8; 16]).is_ok());
        assert!(backend.write_texture(tex, 2, 2, &[0u8; 15]).is_err());
        assert!(backend.write_texture(tex, 3, 2, &[0u8; 24]).is_err());
    }
}
