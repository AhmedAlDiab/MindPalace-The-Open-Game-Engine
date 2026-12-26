use std::collections::HashMap;

use mp_core::Color;
use mp_render::{
    BackendLimits, BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc, BindGroupLayoutId,
    BufferDesc, BufferId, CommandList, FormatFeatures, GpuBackend, HeadlessRecorderBackend, LoadOp,
    PipelineDesc, PipelineId, RenderError, RenderTargetDesc, RenderTargetId, RenderTargetInfo,
    SamplerDesc, SamplerId, TextureDesc, TextureFormat, TextureId,
};
use mp_render_2d::HeadlessRenderer;

use super::*;

struct StubValidationBackend {
    inner: HeadlessRecorderBackend,
    results: HashMap<TextureId, Result<(), String>>,
    reject_next_as_immediate: Option<String>,
}

impl StubValidationBackend {
    fn new() -> Self {
        Self {
            inner: HeadlessRecorderBackend::new(),
            results: HashMap::new(),
            reject_next_as_immediate: None,
        }
    }
}

impl GpuBackend for StubValidationBackend {
    fn limits(&self) -> BackendLimits {
        self.inner.limits()
    }
    fn format_features(&self, format: TextureFormat) -> FormatFeatures {
        self.inner.format_features(format)
    }
    fn create_buffer(&mut self, desc: &BufferDesc<'_>) -> Result<BufferId, RenderError> {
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
    fn create_texture_pending_validation(
        &mut self,
        desc: &TextureDesc<'_>,
    ) -> Result<TextureId, RenderError> {
        let id = self.inner.create_texture(desc)?;
        if let Some(err) = self.reject_next_as_immediate.take() {
            self.results.insert(id, Err(err));
        }
        Ok(id)
    }
    fn poll_pending_texture_validation(&mut self, id: TextureId) -> Option<Result<(), String>> {
        self.results.remove(&id)
    }
    fn destroy_texture(&mut self, id: TextureId) {
        self.results.remove(&id);
        self.inner.destroy_texture(id);
    }
    fn write_texture(
        &self,
        id: TextureId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError> {
        self.inner.write_texture(id, width, height, rgba)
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

#[test]
fn unchanged_depth_reuses_target_and_invalid_resize_keeps_it() {
    let mut h = HeadlessRenderer::new(8, 8).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(h.backend_mut(), 8, 8).unwrap();
    let old = r.depth_texture_id().unwrap();
    r.ensure_depth(h.backend_mut(), 8, 8).unwrap();
    assert_eq!(r.depth_texture_id(), Some(old));
    assert!(r.ensure_depth(h.backend_mut(), u32::MAX, 8).is_err());
    assert_eq!(r.depth_texture_id(), Some(old));
    r.ensure_depth(h.backend_mut(), 8, 8).unwrap();
    assert_eq!(r.failed_depth, None);
    r.destroy(h.backend_mut());
}

#[test]
fn oversized_resize_keeps_candidate_validation_until_return() {
    let mut b = StubValidationBackend::new();
    let mut r = Renderer3D::new(&mut b, TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(&mut b, 8, 8).unwrap();
    let id = r.depth_texture_id().unwrap();
    assert!(r.pending_depth_check.is_some());
    assert!(r.ensure_depth(&mut b, u32::MAX, 8).is_err());
    assert_eq!(r.depth_texture_id(), Some(id));
    assert!(r.pending_depth_check.is_some());
    r.ensure_depth(&mut b, 8, 8).unwrap();
    assert_eq!(r.depth_texture_id(), Some(id));
    assert_eq!(r.failed_depth, None);
    b.results.insert(id, Err("validation failed".into()));
    r.poll_depth_check(&mut b);
    assert!(r.depth_texture_id().is_none());
    assert!(r.pending_depth_check.is_none());
    assert_eq!(r.failed_depth, Some((8, 8)));
    r.destroy(&mut b);
}

#[test]
fn scoped_failure_latches_clear_preserves_overlay_and_recovers() {
    let mut h = HeadlessRenderer::new(32, 32).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(h.backend_mut(), 32, 32).unwrap();
    let id = r.depth_texture_id().unwrap();
    r.pending_depth_check = None;
    r.failed_depth = Some((32, 32));
    if let Some(old) = r.depth.take() {
        h.backend_mut().destroy_texture(old.id);
    }
    let _ = id;
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.draw_frame(backend, cmd, target, 32, 32, LoadOp::Clear(Color::WHITE));
    });
    assert_eq!(r.failed_depth, Some((32, 32)));
    assert_eq!(&h.read_rgba().unwrap()[..4], &[255; 4]);
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.draw_frame(backend, cmd, target, 32, 32, LoadOp::Load);
    });
    assert_eq!(&h.read_rgba().unwrap()[..4], &[0, 0, 0, 255]);
    r.ensure_depth(h.backend_mut(), 31, 32).unwrap();
    assert_eq!(r.failed_depth, None);
    assert_eq!(r.depth_size(), Some((31, 32)));
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.draw_frame(backend, cmd, target, 32, 32, LoadOp::Load);
    });
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 0)
    );
    r.destroy(h.backend_mut());
}

#[test]
fn pending_check_does_not_delay_mesh_draw() {
    let mut h = HeadlessRenderer::new(32, 32).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.draw_frame(backend, cmd, target, 32, 32, LoadOp::Load);
    });
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 0)
    );
    if let Some(id) = r.depth_texture_id() {
        r.pending_depth_check = Some((id, (32, 32)));
    }
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.draw_frame(backend, cmd, target, 32, 32, LoadOp::Load);
    });
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 0)
    );
    r.destroy(h.backend_mut());
}

#[test]
fn stale_completion_does_not_clear_new_target() {
    let mut b = StubValidationBackend::new();
    let mut r = Renderer3D::new(&mut b, TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(&mut b, 8, 8).unwrap();
    let stale_id = r.depth_texture_id().unwrap();
    r.ensure_depth(&mut b, 7, 8).unwrap();
    b.results
        .insert(stale_id, Err("stale validation error".into()));
    r.pending_depth_check = Some((stale_id, (8, 8)));
    r.poll_depth_check(&mut b);
    assert_eq!(r.depth_size(), Some((7, 8)));
    assert_eq!(r.failed_depth, None);
    assert!(r.pending_depth_check.is_none());
    r.destroy(&mut b);
}

#[test]
fn immediately_ready_error_rejects_candidate_before_draw() {
    let mut b = StubValidationBackend::new();
    let mut r = Renderer3D::new(&mut b, TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(&mut b, 8, 8).unwrap();
    b.reject_next_as_immediate = Some("immediate invalid depth".into());
    assert!(r.ensure_depth(&mut b, 9, 9).is_err());
    assert!(r.depth_texture_id().is_none());
    assert_eq!(r.failed_depth, Some((9, 9)));
    let mut cmd = CommandList::new();
    r.draw_frame(
        &mut b,
        &mut cmd,
        mp_render::RenderTargetRef::Surface,
        9,
        9,
        LoadOp::Clear(Color::rgb(0.0, 1.0, 0.0)),
    );
    b.submit(&cmd).unwrap();
    assert_eq!(b.inner.last_frame().unwrap().passes.len(), 1);
    r.destroy(&mut b);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn renderer_remains_send() {
    fn assert_send<T: Send>() {}
    assert_send::<Renderer3D>();
}

#[test]
fn format_rebuild_keeps_depth_and_uniforms() {
    let mut h = HeadlessRenderer::new(8, 8).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(h.backend_mut(), 8, 8).unwrap();
    let depth = r.depth_texture_id().unwrap();
    let scene = *r.scene_uniform();
    let object = *r.object_uniform();
    r.rebuild_for_format(h.backend_mut(), TextureFormat::Rgba8Unorm)
        .unwrap();
    assert_eq!(r.format(), TextureFormat::Rgba8Unorm);
    assert_eq!(r.depth_texture_id(), Some(depth));
    assert_eq!(*r.scene_uniform(), scene);
    assert_eq!(*r.object_uniform(), object);
    assert!(
        r.rebuild_for_format(h.backend_mut(), TextureFormat::Depth24Plus)
            .is_err()
    );
    assert_eq!(r.format(), TextureFormat::Rgba8Unorm);
    r.destroy(h.backend_mut());
}
