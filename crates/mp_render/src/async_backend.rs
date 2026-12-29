//! Concrete enum wrapper bridging object-safe plugins to [`AsyncGpuBackend`].

use crate::RenderError;
use crate::backend::{AsyncGpuBackend, GpuBackend};
use crate::backend_headless::HeadlessRecorderBackend;
use crate::backend_wgpu::WgpuBackend;
use crate::command_list::CommandList;
use crate::handles::{
    BindGroupId, BindGroupLayoutId, BufferId, PipelineId, RenderTargetId, SamplerId, TextureId,
};
use crate::render_graph::RenderGraph;
use crate::types::{
    BackendLimits, BindGroupEntryDesc, BindGroupLayoutEntryDesc, BufferDesc, FormatFeatures,
    PipelineDesc, RenderTargetDesc, RenderTargetInfo, SamplerDesc, TextureDesc, TextureFormat,
};

/// Concrete [`AsyncGpuBackend`] wrapper passed to async render-stage hooks.
///
/// Using a closed enum keeps `GamePlugin` object-safe while letting browser
/// (`wasm32`) hosts route WGSL validation and checked pipeline creation through
/// [`WgpuBackend`]'s non-blocking async paths, and native unit tests run
/// deterministically against [`HeadlessRecorderBackend`].
pub enum AsyncBackend<'a> {
    /// Live `wgpu` backend (desktop, Android, and browser `wasm32`).
    Wgpu(&'a mut WgpuBackend),
    /// Deterministic headless recorder backend for native tests and tooling.
    Headless(&'a mut HeadlessRecorderBackend),
}

macro_rules! dispatch {
    ($self:expr, $inner:ident => $body:expr) => {
        match $self {
            Self::Wgpu($inner) => $body,
            Self::Headless($inner) => $body,
        }
    };
}

impl GpuBackend for AsyncBackend<'_> {
    fn limits(&self) -> BackendLimits {
        dispatch!(self, b => b.limits())
    }

    fn format_features(&self, format: TextureFormat) -> FormatFeatures {
        dispatch!(self, b => b.format_features(format))
    }

    fn create_buffer(&mut self, desc: &BufferDesc<'_>) -> Result<BufferId, RenderError> {
        dispatch!(self, b => b.create_buffer(desc))
    }

    fn destroy_buffer(&mut self, id: BufferId) {
        dispatch!(self, b => b.destroy_buffer(id))
    }

    fn write_buffer_immediate(
        &self,
        id: BufferId,
        offset: u64,
        data: &[u8],
    ) -> Result<(), RenderError> {
        dispatch!(self, b => b.write_buffer_immediate(id, offset, data))
    }

    fn create_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        dispatch!(self, b => b.create_texture(desc))
    }

    fn destroy_texture(&mut self, id: TextureId) {
        dispatch!(self, b => b.destroy_texture(id))
    }

    fn write_texture(
        &self,
        id: TextureId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError> {
        dispatch!(self, b => b.write_texture(id, width, height, rgba))
    }

    fn write_texture_mip(
        &self,
        id: TextureId,
        mip_level: u32,
        width: u32,
        height: u32,
        bytes_per_row: u32,
        data: &[u8],
    ) -> Result<(), RenderError> {
        dispatch!(self, b => b.write_texture_mip(id, mip_level, width, height, bytes_per_row, data))
    }

    fn create_texture_pending_validation(
        &mut self,
        desc: &TextureDesc<'_>,
    ) -> Result<TextureId, RenderError> {
        dispatch!(self, b => b.create_texture_pending_validation(desc))
    }

    fn poll_pending_texture_validation(&mut self, id: TextureId) -> Option<Result<(), String>> {
        dispatch!(self, b => b.poll_pending_texture_validation(id))
    }

    fn create_sampler(&mut self, desc: &SamplerDesc<'_>) -> Result<SamplerId, RenderError> {
        dispatch!(self, b => b.create_sampler(desc))
    }

    fn destroy_sampler(&mut self, id: SamplerId) {
        dispatch!(self, b => b.destroy_sampler(id))
    }

    fn create_bind_group_layout(
        &mut self,
        label: &str,
        entries: &[BindGroupLayoutEntryDesc],
    ) -> Result<BindGroupLayoutId, RenderError> {
        dispatch!(self, b => b.create_bind_group_layout(label, entries))
    }

    fn destroy_bind_group_layout(&mut self, id: BindGroupLayoutId) {
        dispatch!(self, b => b.destroy_bind_group_layout(id))
    }

    fn create_bind_group(
        &mut self,
        label: &str,
        layout: BindGroupLayoutId,
        entries: &[BindGroupEntryDesc],
    ) -> Result<BindGroupId, RenderError> {
        dispatch!(self, b => b.create_bind_group(label, layout, entries))
    }

    fn destroy_bind_group(&mut self, id: BindGroupId) {
        dispatch!(self, b => b.destroy_bind_group(id))
    }

    fn create_pipeline(&mut self, desc: &PipelineDesc<'_>) -> Result<PipelineId, RenderError> {
        dispatch!(self, b => b.create_pipeline(desc))
    }

    fn destroy_pipeline(&mut self, id: PipelineId) {
        dispatch!(self, b => b.destroy_pipeline(id))
    }

    fn create_render_target(
        &mut self,
        desc: &RenderTargetDesc<'_>,
    ) -> Result<RenderTargetInfo, RenderError> {
        dispatch!(self, b => b.create_render_target(desc))
    }

    fn destroy_render_target(&mut self, id: RenderTargetId) {
        dispatch!(self, b => b.destroy_render_target(id))
    }

    fn render_target_info(&self, id: RenderTargetId) -> Option<RenderTargetInfo> {
        dispatch!(self, b => b.render_target_info(id))
    }

    fn render_target_is_readable(&self, id: RenderTargetId) -> bool {
        dispatch!(self, b => b.render_target_is_readable(id))
    }

    fn validate_wgsl(&self, label: &str, wgsl: &str) -> Result<(), RenderError> {
        dispatch!(self, b => b.validate_wgsl(label, wgsl))
    }

    fn submit(&mut self, list: &CommandList) -> Result<(), RenderError> {
        dispatch!(self, b => b.submit(list))
    }

    fn submit_graph(&mut self, graph: &mut RenderGraph) -> Result<(), RenderError> {
        dispatch!(self, b => b.submit_graph(graph))
    }

    fn mark_depth_failed(&self) {
        dispatch!(self, b => b.mark_depth_failed())
    }

    fn take_depth_failed(&self) -> bool {
        dispatch!(self, b => b.take_depth_failed())
    }
}

impl AsyncGpuBackend for AsyncBackend<'_> {
    async fn create_texture_checked_async(
        &mut self,
        desc: &TextureDesc<'_>,
        initial_rgba: Option<&[u8]>,
    ) -> Result<TextureId, RenderError> {
        match self {
            Self::Wgpu(b) => b.create_texture_checked_async(desc, initial_rgba).await,
            Self::Headless(b) => b.create_texture_checked_async(desc, initial_rgba).await,
        }
    }

    async fn create_pipeline_checked_async(
        &mut self,
        desc: &PipelineDesc<'_>,
    ) -> Result<PipelineId, RenderError> {
        match self {
            Self::Wgpu(b) => b.create_pipeline_checked_async(desc).await,
            Self::Headless(b) => b.create_pipeline_checked_async(desc).await,
        }
    }

    async fn validate_wgsl_async(&self, label: &str, wgsl: &str) -> Result<(), RenderError> {
        match self {
            Self::Wgpu(b) => b.validate_wgsl_async(label, wgsl).await,
            Self::Headless(b) => b.validate_wgsl_async(label, wgsl).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ColorWriteMask, CullMode, TextureUsage};

    #[test]
    fn headless_async_backend_forwards_checked_calls() {
        let mut inner = HeadlessRecorderBackend::new();
        let mut backend = AsyncBackend::Headless(&mut inner);
        pollster::block_on(async {
            let tex = backend
                .create_texture_checked_async(
                    &TextureDesc {
                        label: "async-tex",
                        width: 1,
                        height: 1,
                        format: TextureFormat::Rgba8Unorm,
                        usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
                        sample_count: 1,
                    },
                    Some(&[255, 255, 255, 255]),
                )
                .await
                .unwrap();
            backend
                .validate_wgsl_async("async-wgsl", "@vertex fn vs_main() {}")
                .await
                .unwrap();
            let pipe = backend
                .create_pipeline_checked_async(&PipelineDesc {
                    label: "async-pipe",
                    wgsl: "@vertex fn vs_main() {}",
                    vertex_entry: "vs_main",
                    fragment_entry: None,
                    bind_group_layouts: &[],
                    vertex_buffers: &[],
                    color_format: Some(TextureFormat::Rgba8Unorm),
                    blend: None,
                    color_write_mask: ColorWriteMask::ALL,
                    cull_mode: CullMode::None,
                    depth_stencil: None,
                    sample_count: 1,
                })
                .await
                .unwrap();
            backend.destroy_pipeline(pipe);
            backend.destroy_texture(tex);
        });
        assert_eq!(inner.live_textures(), 0);
        assert_eq!(inner.live_pipelines(), 0);
    }
}
