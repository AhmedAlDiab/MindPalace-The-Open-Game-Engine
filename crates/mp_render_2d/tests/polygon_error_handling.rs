//! Ensures `PolygonPipeline` skips batches cleanly when backend creation fails.

use mp_render::{
    AsyncGpuBackend, BackendLimits, BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc,
    BindGroupLayoutId, BufferDesc, BufferId, CommandList, FormatFeatures, GpuBackend,
    HeadlessRecorderBackend, PipelineDesc, PipelineId, RenderError, RenderTargetDesc,
    RenderTargetId, RenderTargetInfo, RenderTargetRef, SamplerDesc, SamplerId, TextureDesc,
    TextureFormat, TextureId,
};
use mp_render_2d::{BlendMode2D, CameraView, MaskMode, PolygonBatch, PolygonPipeline};

struct FailingBackend {
    inner: HeadlessRecorderBackend,
    fail_pipelines: bool,
    fail_buffers: bool,
}

impl GpuBackend for FailingBackend {
    fn limits(&self) -> BackendLimits {
        self.inner.limits()
    }
    fn format_features(&self, format: TextureFormat) -> FormatFeatures {
        self.inner.format_features(format)
    }
    fn create_buffer(&mut self, desc: &BufferDesc<'_>) -> Result<BufferId, RenderError> {
        if self.fail_buffers {
            return Err(RenderError::Readback("buffer boom".into()));
        }
        self.inner.create_buffer(desc)
    }
    fn destroy_buffer(&mut self, id: BufferId) {
        self.inner.destroy_buffer(id);
    }
    fn write_buffer_immediate(
        &self,
        id: BufferId,
        offset: u64,
        data: &[u8],
    ) -> Result<(), RenderError> {
        self.inner.write_buffer_immediate(id, offset, data)
    }
    fn create_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        self.inner.create_texture(desc)
    }
    fn destroy_texture(&mut self, id: TextureId) {
        self.inner.destroy_texture(id);
    }
    fn write_texture(&self, id: TextureId, w: u32, h: u32, rgba: &[u8]) -> Result<(), RenderError> {
        self.inner.write_texture(id, w, h, rgba)
    }
    fn create_sampler(&mut self, desc: &SamplerDesc<'_>) -> Result<SamplerId, RenderError> {
        self.inner.create_sampler(desc)
    }
    fn destroy_sampler(&mut self, id: SamplerId) {
        self.inner.destroy_sampler(id);
    }
    fn create_bind_group_layout(
        &mut self,
        label: &str,
        entries: &[BindGroupLayoutEntryDesc],
    ) -> Result<BindGroupLayoutId, RenderError> {
        self.inner.create_bind_group_layout(label, entries)
    }
    fn destroy_bind_group_layout(&mut self, id: BindGroupLayoutId) {
        self.inner.destroy_bind_group_layout(id);
    }
    fn create_bind_group(
        &mut self,
        label: &str,
        layout: BindGroupLayoutId,
        entries: &[BindGroupEntryDesc],
    ) -> Result<BindGroupId, RenderError> {
        self.inner.create_bind_group(label, layout, entries)
    }
    fn destroy_bind_group(&mut self, id: BindGroupId) {
        self.inner.destroy_bind_group(id);
    }
    fn create_pipeline(&mut self, desc: &PipelineDesc<'_>) -> Result<PipelineId, RenderError> {
        if self.fail_pipelines {
            return Err(RenderError::Shader("pipeline boom".into()));
        }
        self.inner.create_pipeline(desc)
    }
    fn destroy_pipeline(&mut self, id: PipelineId) {
        self.inner.destroy_pipeline(id);
    }
    fn create_render_target(
        &mut self,
        desc: &RenderTargetDesc<'_>,
    ) -> Result<RenderTargetInfo, RenderError> {
        self.inner.create_render_target(desc)
    }
    fn destroy_render_target(&mut self, id: RenderTargetId) {
        self.inner.destroy_render_target(id);
    }
    fn render_target_info(&self, id: RenderTargetId) -> Option<RenderTargetInfo> {
        self.inner.render_target_info(id)
    }
    fn validate_wgsl(&self, label: &str, wgsl: &str) -> Result<(), RenderError> {
        self.inner.validate_wgsl(label, wgsl)
    }
    fn submit(&mut self, list: &CommandList) -> Result<(), RenderError> {
        self.inner.submit(list)
    }
    fn mark_depth_failed(&self) {
        self.inner.mark_depth_failed();
    }
    fn take_depth_failed(&self) -> bool {
        self.inner.take_depth_failed()
    }
}

impl AsyncGpuBackend for FailingBackend {}

#[test]
fn polygon_pipeline_skips_batch_without_panicking_on_backend_failure() {
    let mut backend = FailingBackend {
        inner: HeadlessRecorderBackend::new(),
        fail_pipelines: false,
        fail_buffers: false,
    };
    let mut pipe = PolygonPipeline::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();

    // Failing lazy pipeline variant creation must skip cleanly.
    backend.fail_pipelines = true;
    let mut batch = PolygonBatch::new();
    batch.push_triangle([0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [1.0; 4]);
    let mut cmd = CommandList::new();
    pipe.record_ex(
        &mut backend,
        &mut cmd,
        RenderTargetRef::Surface,
        (64, 64),
        CameraView::centered_on((64, 64)),
        None,
        &batch,
        BlendMode2D::Additive,
        MaskMode::None,
        None,
        0,
    );
    assert!(cmd.passes().is_empty(), "failed pipeline must skip batch");

    // Failing vertex buffer growth must also skip cleanly without panic.
    backend.fail_pipelines = false;
    backend.fail_buffers = true;
    let mut huge = PolygonBatch::new();
    for i in 0..400u32 {
        huge.push_triangle(
            [i as f32, 0.0],
            [i as f32 + 1.0, 0.0],
            [i as f32, 1.0],
            [1.0; 4],
        );
    }
    let mut cmd2 = CommandList::new();
    pipe.record_ex(
        &mut backend,
        &mut cmd2,
        RenderTargetRef::Surface,
        (64, 64),
        CameraView::centered_on((64, 64)),
        None,
        &huge,
        BlendMode2D::Alpha,
        MaskMode::None,
        None,
        0,
    );
    assert!(cmd2.passes().is_empty(), "failed vb growth must skip batch");

    pipe.destroy(&mut backend);
    assert_eq!(backend.inner.live_buffers(), 0);
    assert_eq!(backend.inner.live_bind_groups(), 0);
    assert_eq!(backend.inner.live_pipelines(), 0);
}
