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
    /// Limits.
    fn limits(&self) -> BackendLimits;
    /// Format features.
    fn format_features(&self, format: TextureFormat) -> FormatFeatures;

    /// Create buffer.
    fn create_buffer(&mut self, desc: &BufferDesc<'_>) -> Result<BufferId, RenderError>;
    /// Destroy buffer.
    fn destroy_buffer(&mut self, id: BufferId);
    /// Write buffer immediate.
    fn write_buffer_immediate(
        &self,
        id: BufferId,
        offset: u64,
        data: &[u8],
    ) -> Result<(), RenderError>;

    /// Create texture.
    fn create_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError>;
    /// Destroy texture.
    fn destroy_texture(&mut self, id: TextureId);
    /// Write texture.
    fn write_texture(
        &self,
        id: TextureId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError>;

    /// Upload raw or block-compressed bytes for a single mip level.
    ///
    /// The default implementation delegates `mip_level == 0` to
    /// [`Self::write_texture`] (which uses the texture's packed row stride)
    /// and returns an error for `mip_level > 0` when multi-mip uploads are
    /// unsupported by the backend.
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
                "backend supports mip 0 uploads only".into(),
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

    /// Create sampler.
    fn create_sampler(&mut self, desc: &SamplerDesc<'_>) -> Result<SamplerId, RenderError>;
    /// Destroy sampler.
    fn destroy_sampler(&mut self, id: SamplerId);

    /// Create bind group layout.
    fn create_bind_group_layout(
        &mut self,
        label: &str,
        entries: &[BindGroupLayoutEntryDesc],
    ) -> Result<BindGroupLayoutId, RenderError>;
    /// Destroy bind group layout.
    fn destroy_bind_group_layout(&mut self, id: BindGroupLayoutId);

    /// Create bind group.
    fn create_bind_group(
        &mut self,
        label: &str,
        layout: BindGroupLayoutId,
        entries: &[BindGroupEntryDesc],
    ) -> Result<BindGroupId, RenderError>;
    /// Destroy bind group.
    fn destroy_bind_group(&mut self, id: BindGroupId);

    /// Create pipeline.
    fn create_pipeline(&mut self, desc: &PipelineDesc<'_>) -> Result<PipelineId, RenderError>;
    /// Destroy pipeline.
    fn destroy_pipeline(&mut self, id: PipelineId);

    /// Create render target.
    fn create_render_target(
        &mut self,
        desc: &RenderTargetDesc<'_>,
    ) -> Result<RenderTargetInfo, RenderError>;
    /// Destroy render target.
    fn destroy_render_target(&mut self, id: RenderTargetId);
    /// Render target info.
    fn render_target_info(&self, id: RenderTargetId) -> Option<RenderTargetInfo>;

    /// Whether an offscreen render target was created with `readable_by_shader: true`.
    fn render_target_is_readable(&self, _id: RenderTargetId) -> bool {
        false
    }

    /// Validate WGSL.
    fn validate_wgsl(&self, label: &str, wgsl: &str) -> Result<(), RenderError>;

    /// Submit.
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

    /// Mark depth failed.
    fn mark_depth_failed(&self);
    /// Take depth failed.
    fn take_depth_failed(&self) -> bool;
}

/// Async validation extension for browser (`wasm32`) and async native setup.
///
/// Default implementations delegate to synchronous [`GpuBackend`] methods so
/// CPU recorder backends require no extra boilerplate.
#[allow(async_fn_in_trait)]
pub trait AsyncGpuBackend: GpuBackend {
    /// Create texture checked async.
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

    /// Create pipeline checked async.
    async fn create_pipeline_checked_async(
        &mut self,
        desc: &PipelineDesc<'_>,
    ) -> Result<PipelineId, RenderError> {
        self.create_pipeline(desc)
    }

    /// Validate WGSL async.
    async fn validate_wgsl_async(&self, label: &str, wgsl: &str) -> Result<(), RenderError> {
        self.validate_wgsl(label, wgsl)
    }
}
