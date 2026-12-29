//! Zero-allocation per-frame command list and pass recorder.

use std::ops::Range;

use mp_core::Color;

use crate::handles::{BindGroupId, BufferId, PipelineId, RenderTargetId, RenderTargetRef};
use crate::types::{ColorAttachmentDesc, IndexFormat, RenderPassDesc, Scissor, Viewport};

/// Maximum dynamic uniform offsets carried inline per `SetBindGroup` command.
pub const MAX_DYNAMIC_OFFSETS: usize = 4;

/// Deferred buffer write staged in `CommandList::upload_data`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferUpload {
    /// Buffer.
    pub buffer: BufferId,
    /// Dst offset.
    pub dst_offset: u64,
    /// Data start.
    pub data_start: u32,
    /// Data length.
    pub data_len: u32,
}

/// One backend-agnostic draw or state command inside a recorded render pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawCmd {
    /// Set viewport variant.
    SetViewport(Viewport),
    /// Set scissor variant.
    SetScissor(Scissor),
    /// Set pipeline variant.
    SetPipeline(PipelineId),
    /// Set stencil reference variant.
    SetStencilReference(u32),
    /// Set bind group variant.
    SetBindGroup {
        /// Slot.
        slot: u32,
        /// Group.
        group: BindGroupId,
        /// Dynamic offsets.
        dynamic_offsets: [u32; MAX_DYNAMIC_OFFSETS],
        /// Dynamic offset count.
        dynamic_offset_count: u8,
    },
    /// Set vertex buffer variant.
    SetVertexBuffer {
        /// Slot.
        slot: u32,
        /// Buffer.
        buffer: BufferId,
        /// Offset.
        offset: u64,
        /// Size.
        size: u64,
    },
    /// Set index buffer variant.
    SetIndexBuffer {
        /// Buffer.
        buffer: BufferId,
        /// Offset.
        offset: u64,
        /// Size.
        size: u64,
        /// Format.
        format: IndexFormat,
    },
    /// Draw variant.
    Draw {
        /// Vertices start.
        vertices_start: u32,
        /// Vertices end.
        vertices_end: u32,
        /// Instances start.
        instances_start: u32,
        /// Instances end.
        instances_end: u32,
    },
    /// Draw indexed variant.
    DrawIndexed {
        /// Indices start.
        indices_start: u32,
        /// Indices end.
        indices_end: u32,
        /// Base vertex.
        base_vertex: i32,
        /// Instances start.
        instances_start: u32,
        /// Instances end.
        instances_end: u32,
    },
}

/// Recorded pass metadata pointing into `CommandList::cmds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordedPass {
    /// Descriptor.
    pub desc: RenderPassDesc,
    /// Command start.
    pub cmd_start: u32,
    /// Command count.
    pub cmd_count: u32,
}

/// Reusable frame command list. Calling [`CommandList::reset`] clears all
/// staging arenas in place without releasing heap capacity.
#[derive(Clone, Debug, Default)]
pub struct CommandList {
    upload_data: Vec<u8>,
    uploads: Vec<BufferUpload>,
    passes: Vec<RecordedPass>,
    pass_overrides: Vec<(Option<Viewport>, Option<Scissor>)>,
    cmds: Vec<DrawCmd>,
}

impl CommandList {
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return a copy configured with capacity.
    pub fn with_capacity(upload_bytes: usize, uploads: usize, passes: usize, cmds: usize) -> Self {
        Self {
            upload_data: Vec::with_capacity(upload_bytes),
            uploads: Vec::with_capacity(uploads),
            passes: Vec::with_capacity(passes),
            pass_overrides: Vec::with_capacity(passes),
            cmds: Vec::with_capacity(cmds),
        }
    }

    /// Clear all recorded uploads, passes, and commands while retaining capacity.
    pub fn reset(&mut self) {
        self.upload_data.clear();
        self.uploads.clear();
        self.passes.clear();
        self.pass_overrides.clear();
        self.cmds.clear();
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.uploads.is_empty() && self.passes.is_empty()
    }

    /// Stage `bytes` for upload to `buffer` at `dst_offset` before pass execution.
    pub fn upload_buffer(&mut self, buffer: BufferId, dst_offset: u64, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let total = self
            .upload_data
            .len()
            .checked_add(bytes.len())
            .expect("upload staging overflow");
        let _ = u32::try_from(total).expect("upload staging overflow");
        let data_start = u32::try_from(self.upload_data.len()).expect("upload staging overflow");
        let data_len = u32::try_from(bytes.len()).expect("upload slice overflow");
        self.upload_data.extend_from_slice(bytes);
        self.uploads.push(BufferUpload {
            buffer,
            dst_offset,
            data_start,
            data_len,
        });
    }

    /// Record a standalone clear pass on `target`.
    pub fn clear_target(&mut self, label: &'static str, target: RenderTargetRef, color: Color) {
        let pass = self.begin_pass(RenderPassDesc {
            label,
            color: Some(ColorAttachmentDesc::clear(target, color)),
            depth_stencil: None,
        });
        pass.finish();
    }

    /// Record a standalone clear pass on `target` with the default label.
    pub fn clear_color(&mut self, target: RenderTargetRef, color: Color) {
        self.clear_target("mp-clear", target, color);
    }

    /// Begin recording commands for a render pass. The pass is committed when
    /// [`PassRecorder::finish`] is called or the guard drops.
    pub fn begin_pass(&mut self, desc: RenderPassDesc) -> PassRecorder<'_> {
        let cmd_start = u32::try_from(self.cmds.len()).expect("command buffer overflow");
        let pass_index = self.passes.len();
        self.passes.push(RecordedPass {
            desc,
            cmd_start,
            cmd_count: 0,
        });
        self.pass_overrides.push((None, None));
        PassRecorder {
            list: self,
            pass_index,
            cmd_start,
        }
    }

    /// Uploads.
    pub fn uploads(&self) -> &[BufferUpload] {
        &self.uploads
    }

    /// Upload bytes.
    pub fn upload_bytes(&self, upload: &BufferUpload) -> &[u8] {
        let start = upload.data_start as usize;
        let end = start + upload.data_len as usize;
        &self.upload_data[start..end]
    }

    /// Passes.
    pub fn passes(&self) -> &[RecordedPass] {
        &self.passes
    }

    /// Pass cmds.
    pub fn pass_cmds(&self, pass: &RecordedPass) -> &[DrawCmd] {
        let start = pass.cmd_start as usize;
        let end = start + pass.cmd_count as usize;
        &self.cmds[start..end]
    }

    pub(crate) fn pass_override(&self, pass_index: usize) -> (Option<Viewport>, Option<Scissor>) {
        self.pass_overrides
            .get(pass_index)
            .copied()
            .unwrap_or((None, None))
    }

    pub(crate) fn writes_offscreen_target(&self, rt: RenderTargetId) -> bool {
        let needle = RenderTargetRef::Offscreen(rt);
        self.passes.iter().any(|p| {
            p.desc
                .color
                .is_some_and(|c| c.target == needle || c.resolve_target == Some(needle))
        })
    }

    pub(crate) fn append_with_overrides(
        &mut self,
        src: &CommandList,
        target: RenderTargetRef,
        viewport: Option<Viewport>,
        scissor: Option<Scissor>,
        resolve_target: Option<RenderTargetRef>,
        depth_stencil: Option<crate::types::DepthStencilAttachmentDesc>,
    ) -> Result<(), crate::render_graph::RenderGraphError> {
        let base_data = u32::try_from(self.upload_data.len())
            .map_err(|_| crate::render_graph::RenderGraphError::CommandOverflow)?;
        let next_upload_len = self
            .upload_data
            .len()
            .checked_add(src.upload_data.len())
            .ok_or(crate::render_graph::RenderGraphError::CommandOverflow)?;
        let _ = u32::try_from(next_upload_len)
            .map_err(|_| crate::render_graph::RenderGraphError::CommandOverflow)?;
        self.upload_data.extend_from_slice(&src.upload_data);
        for upload in &src.uploads {
            let data_start = base_data
                .checked_add(upload.data_start)
                .ok_or(crate::render_graph::RenderGraphError::CommandOverflow)?;
            self.uploads.push(BufferUpload {
                buffer: upload.buffer,
                dst_offset: upload.dst_offset,
                data_start,
                data_len: upload.data_len,
            });
        }
        for (src_idx, pass) in src.passes.iter().enumerate() {
            let mut desc = pass.desc;
            let is_direct_target = desc.color.is_some_and(|c| c.target == target);
            let matches_target = desc
                .color
                .is_some_and(|c| c.target == target || c.resolve_target == Some(target));
            if is_direct_target {
                if let Some(ref mut color) = desc.color
                    && resolve_target.is_some()
                {
                    color.resolve_target = resolve_target;
                }
                if depth_stencil.is_some() && desc.depth_stencil.is_none() {
                    desc.depth_stencil = depth_stencil;
                }
            }
            let (src_vp, src_sc) = src.pass_override(src_idx);
            let pass_override = if matches_target {
                (viewport.or(src_vp), scissor.or(src_sc))
            } else {
                (src_vp, src_sc)
            };
            let cmd_start = u32::try_from(self.cmds.len())
                .map_err(|_| crate::render_graph::RenderGraphError::CommandOverflow)?;
            if matches_target {
                if let Some(vp) = viewport {
                    self.cmds.push(DrawCmd::SetViewport(vp));
                }
                if let Some(sc) = scissor {
                    self.cmds.push(DrawCmd::SetScissor(sc));
                }
                for cmd in src.pass_cmds(pass) {
                    if matches!(cmd, DrawCmd::SetViewport(_)) && viewport.is_some() {
                        continue;
                    }
                    if matches!(cmd, DrawCmd::SetScissor(_)) && scissor.is_some() {
                        continue;
                    }
                    self.cmds.push(*cmd);
                }
            } else {
                self.cmds.extend_from_slice(src.pass_cmds(pass));
            }
            let cmd_end = u32::try_from(self.cmds.len())
                .map_err(|_| crate::render_graph::RenderGraphError::CommandOverflow)?;
            let cmd_count = cmd_end
                .checked_sub(cmd_start)
                .ok_or(crate::render_graph::RenderGraphError::CommandOverflow)?;
            self.passes.push(RecordedPass {
                desc,
                cmd_start,
                cmd_count,
            });
            self.pass_overrides.push(pass_override);
        }
        Ok(())
    }
}

/// RAII command recorder scoped to one render pass.
pub struct PassRecorder<'a> {
    list: &'a mut CommandList,
    pass_index: usize,
    cmd_start: u32,
}

impl PassRecorder<'_> {
    /// Set viewport.
    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.list.cmds.push(DrawCmd::SetViewport(viewport));
    }

    /// Set scissor.
    pub fn set_scissor(&mut self, scissor: Scissor) {
        self.list.cmds.push(DrawCmd::SetScissor(scissor));
    }

    /// Set pipeline.
    pub fn set_pipeline(&mut self, pipeline: PipelineId) {
        self.list.cmds.push(DrawCmd::SetPipeline(pipeline));
    }

    /// Set stencil reference.
    pub fn set_stencil_reference(&mut self, reference: u32) {
        self.list.cmds.push(DrawCmd::SetStencilReference(reference));
    }

    /// Set bind group.
    pub fn set_bind_group(&mut self, slot: u32, group: BindGroupId, offsets: &[u32]) {
        assert!(
            offsets.len() <= MAX_DYNAMIC_OFFSETS,
            "bind group dynamic offsets exceed MAX_DYNAMIC_OFFSETS ({MAX_DYNAMIC_OFFSETS})"
        );
        let mut dynamic_offsets = [0_u32; MAX_DYNAMIC_OFFSETS];
        dynamic_offsets[..offsets.len()].copy_from_slice(offsets);
        self.list.cmds.push(DrawCmd::SetBindGroup {
            slot,
            group,
            dynamic_offsets,
            dynamic_offset_count: offsets.len() as u8,
        });
    }

    /// Set vertex buffer.
    pub fn set_vertex_buffer(&mut self, slot: u32, buffer: BufferId, offset: u64, size: u64) {
        self.list.cmds.push(DrawCmd::SetVertexBuffer {
            slot,
            buffer,
            offset,
            size,
        });
    }

    /// Set index buffer.
    pub fn set_index_buffer(
        &mut self,
        buffer: BufferId,
        offset: u64,
        size: u64,
        format: IndexFormat,
    ) {
        self.list.cmds.push(DrawCmd::SetIndexBuffer {
            buffer,
            offset,
            size,
            format,
        });
    }

    /// Draw.
    pub fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.list.cmds.push(DrawCmd::Draw {
            vertices_start: vertices.start,
            vertices_end: vertices.end,
            instances_start: instances.start,
            instances_end: instances.end,
        });
    }

    /// Draw indexed.
    pub fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        self.list.cmds.push(DrawCmd::DrawIndexed {
            indices_start: indices.start,
            indices_end: indices.end,
            base_vertex,
            instances_start: instances.start,
            instances_end: instances.end,
        });
    }

    /// Finish.
    pub fn finish(self) {
        drop(self);
    }
}

impl Drop for PassRecorder<'_> {
    fn drop(&mut self) {
        let count = u32::try_from(self.list.cmds.len())
            .expect("command buffer overflow")
            .checked_sub(self.cmd_start)
            .expect("command buffer underflow");
        self.list.passes[self.pass_index].cmd_count = count;
    }
}
