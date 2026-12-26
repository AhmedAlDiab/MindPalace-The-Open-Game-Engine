//! Backend-agnostic GPU resource and command submission traits.

use crate::RenderError;
use crate::command_list::CommandList;
use crate::handles::{
    BindGroupId, BindGroupLayoutId, BufferId, PipelineId, RenderTargetId, SamplerId, TextureId,
};
use crate::types::{
    BackendLimits, BindGroupEntryDesc, BindGroupLayoutEntryDesc, BufferDesc, FormatFeatures,
    PipelineDesc, RenderTargetDesc, RenderTargetInfo, SamplerDesc, TextureDesc, TextureFormat,
};

/// Object-safe GPU backend trait isolating `mp_render_2d` and `mp_render_3d`
/// from `wgpu`. No `wgpu::*` types appear anywhere in this interface.
pub trait GpuBackend {
    fn limits(&self) -> BackendLimits;
    fn format_features(&self, format: TextureFormat) -> FormatFeatures;

    fn create_buffer(&mut self, desc: &BufferDesc<'_>) -> Result<BufferId, RenderError>;
    fn destroy_buffer(&mut self, id: BufferId);
    fn write_buffer_immediate(
        &self,
        id: BufferId,
        offset: u64,
        data: &[u8],
    ) -> Result<(), RenderError>;

    fn create_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError>;
    fn destroy_texture(&mut self, id: TextureId);
    fn write_texture(
        &self,
        id: TextureId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError>;

    /// Upload raw or block-compressed bytes for a single mip level.
    fn write_texture_mip(
        &self,
        id: TextureId,
        mip_level: u32,
        width: u32,
        height: u32,
        _bytes_per_row: u32,
        data: &[u8],
    ) -> Result<(), RenderError> {
        if mip_level == 0 {
            self.write_texture(id, width, height, data)
        } else {
            Err(RenderError::Readback(
                "backend does not support mip uploads".into(),
            ))
        }
    }

    /// Create a texture whose validation result is polled non-blockingly on later frames.
    fn create_texture_pending_validation(
        &mut self,
        desc: &TextureDesc<'_>,
    ) -> Result<TextureId, RenderError> {
        self.create_texture(desc)
    }

    /// Poll a pending texture validation check; returns `None` while pending or untracked.
    fn poll_pending_texture_validation(&mut self, _id: TextureId) -> Option<Result<(), String>> {
        None
    }

    fn create_sampler(&mut self, desc: &SamplerDesc<'_>) -> Result<SamplerId, RenderError>;
    fn destroy_sampler(&mut self, id: SamplerId);

    fn create_bind_group_layout(
        &mut self,
        label: &str,
        entries: &[BindGroupLayoutEntryDesc],
    ) -> Result<BindGroupLayoutId, RenderError>;
    fn destroy_bind_group_layout(&mut self, id: BindGroupLayoutId);

    fn create_bind_group(
        &mut self,
        label: &str,
        layout: BindGroupLayoutId,
        entries: &[BindGroupEntryDesc],
    ) -> Result<BindGroupId, RenderError>;
    fn destroy_bind_group(&mut self, id: BindGroupId);

    fn create_pipeline(&mut self, desc: &PipelineDesc<'_>) -> Result<PipelineId, RenderError>;
    fn destroy_pipeline(&mut self, id: PipelineId);

    fn create_render_target(
        &mut self,
        desc: &RenderTargetDesc<'_>,
    ) -> Result<RenderTargetInfo, RenderError>;
    fn destroy_render_target(&mut self, id: RenderTargetId);
    fn render_target_info(&self, id: RenderTargetId) -> Option<RenderTargetInfo>;

    fn validate_wgsl(&self, label: &str, wgsl: &str) -> Result<(), RenderError>;

    fn submit(&mut self, list: &CommandList) -> Result<(), RenderError>;

    /// Compile `graph` and submit its unified command list.
    fn submit_graph(
        &mut self,
        graph: &mut crate::render_graph::RenderGraph,
    ) -> Result<(), RenderError> {
        let cmd = graph
            .compile()
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        self.submit(cmd)
    }

    fn mark_depth_failed(&self);
    fn take_depth_failed(&self) -> bool;
}

/// Async validation extension for browser (`wasm32`) and async native setup.
///
/// Default implementations delegate to synchronous [`GpuBackend`] methods so
/// CPU recorder backends require no extra boilerplate.
#[allow(async_fn_in_trait)]
pub trait AsyncGpuBackend: GpuBackend {
    async fn create_texture_checked_async(
        &mut self,
        desc: &TextureDesc<'_>,
        initial_rgba: Option<&[u8]>,
    ) -> Result<TextureId, RenderError> {
        let id = self.create_texture(desc)?;
        if let Some(rgba) = initial_rgba
            && let Err(error) = self.write_texture(id, desc.width, desc.height, rgba)
        {
            self.destroy_texture(id);
            return Err(error);
        }
        Ok(id)
    }

    async fn create_pipeline_checked_async(
        &mut self,
        desc: &PipelineDesc<'_>,
    ) -> Result<PipelineId, RenderError> {
        self.create_pipeline(desc)
    }

    async fn validate_wgsl_async(&self, label: &str, wgsl: &str) -> Result<(), RenderError> {
        self.validate_wgsl(label, wgsl)
    }
}
