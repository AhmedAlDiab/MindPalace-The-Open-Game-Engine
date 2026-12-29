//! Security and bounds tests for `MPM2`, `KTX2`, and `Pipeline3D` depth writes.

use mp_render::{
    BackendLimits, BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc, BindGroupLayoutId,
    BufferDesc, BufferId, CommandList, FormatFeatures, GpuBackend, HeadlessRecorderBackend,
    PipelineDesc, PipelineId, RenderError, RenderTargetDesc, RenderTargetId, RenderTargetInfo,
    SamplerDesc, SamplerId, TextureDesc, TextureFormat, TextureId,
};
use mp_render_3d::{
    MAX_LOD_LEVELS, MAX_MESH_INDICES, MAX_MESH_VERTICES, MPM2_MAGIC, MPM2_VERSION, Pipeline3D,
    Pipeline3DConfig, load_ktx2_bytes, parse_baked_asset_bytes,
};

fn mpm2_header(flags: u32, lod_count: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(56);
    b.extend_from_slice(&MPM2_MAGIC);
    b.extend_from_slice(&MPM2_VERSION.to_le_bytes());
    b.extend_from_slice(&flags.to_le_bytes());
    b.extend_from_slice(&lod_count.to_le_bytes());
    b.resize(56, 0);
    b
}

fn push_lod_desc(b: &mut Vec<u8>, vc: u32, ic: u32, v_off: u32, v_len: u32, i_len: u32) {
    b.extend_from_slice(&vc.to_le_bytes());
    b.extend_from_slice(&ic.to_le_bytes());
    b.extend_from_slice(&0.0f32.to_le_bytes());
    b.extend_from_slice(&v_off.to_le_bytes());
    b.extend_from_slice(&v_len.to_le_bytes());
    b.extend_from_slice(&i_len.to_le_bytes());
}

fn build_minimal_ktx2(width: u32, height: u32, vk_format: u32, payload: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    // 12-byte KTX2 identifier.
    b.extend_from_slice(&[
        0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
    ]);
    b.extend_from_slice(&vk_format.to_le_bytes()); // vkFormat
    b.extend_from_slice(&1u32.to_le_bytes()); // typeSize
    b.extend_from_slice(&width.to_le_bytes()); // pixelWidth
    b.extend_from_slice(&height.to_le_bytes()); // pixelHeight
    b.extend_from_slice(&0u32.to_le_bytes()); // pixelDepth
    b.extend_from_slice(&0u32.to_le_bytes()); // layerCount
    b.extend_from_slice(&1u32.to_le_bytes()); // faceCount
    b.extend_from_slice(&1u32.to_le_bytes()); // levelCount
    b.extend_from_slice(&0u32.to_le_bytes()); // supercompressionScheme
    // DFD/KVD/SGD index (24 bytes): all zero except valid minimal DFD offset.
    b.extend_from_slice(&0u32.to_le_bytes()); // dfdByteOffset
    b.extend_from_slice(&0u32.to_le_bytes()); // dfdByteLength
    b.extend_from_slice(&0u32.to_le_bytes()); // kvdByteOffset
    b.extend_from_slice(&0u32.to_le_bytes()); // kvdByteLength
    b.extend_from_slice(&0u64.to_le_bytes()); // sgdByteOffset
    b.extend_from_slice(&0u64.to_le_bytes()); // sgdByteLength
    // Level 0 index (24 bytes): header (80) + level index (24) = 104.
    let byte_offset = (b.len() + 24) as u64;
    let byte_len = payload.len() as u64;
    b.extend_from_slice(&byte_offset.to_le_bytes());
    b.extend_from_slice(&byte_len.to_le_bytes());
    b.extend_from_slice(&byte_len.to_le_bytes());
    b.extend_from_slice(payload);
    b
}

#[test]
fn mpm2_rejects_huge_lod_count_and_overflowing_offsets() {
    assert!(parse_baked_asset_bytes(&mpm2_header(0, u32::MAX)).is_err());
    assert!(parse_baked_asset_bytes(&mpm2_header(0, (MAX_LOD_LEVELS + 1) as u32)).is_err());

    let mut trunc = mpm2_header(0, 2);
    trunc.extend_from_slice(&[0u8; 24]); // only 1 LOD descriptor present
    assert!(parse_baked_asset_bytes(&trunc).is_err());

    // Overflowing v_off + v_len.
    let mut ovf = mpm2_header(0, 1);
    push_lod_desc(&mut ovf, 3, 3, u32::MAX - 4, 16, 12);
    assert!(parse_baked_asset_bytes(&ovf).is_err());

    // Overflowing skin_off + skin_len.
    let mut skin_ovf = mpm2_header(0, 1);
    skin_ovf[32..36].copy_from_slice(&(u32::MAX - 2).to_le_bytes());
    skin_ovf[36..40].copy_from_slice(&8u32.to_le_bytes());
    push_lod_desc(&mut skin_ovf, 0, 0, 80, 0, 0);
    assert!(parse_baked_asset_bytes(&skin_ovf).is_err());

    // Vertex / index ceilings and triangle alignment.
    let mut too_many_v = mpm2_header(0, 1);
    push_lod_desc(&mut too_many_v, MAX_MESH_VERTICES + 1, 3, 80, 0, 0);
    assert!(parse_baked_asset_bytes(&too_many_v).is_err());

    let mut too_many_i = mpm2_header(0, 1);
    push_lod_desc(&mut too_many_i, 3, MAX_MESH_INDICES + 3, 80, 0, 0);
    assert!(parse_baked_asset_bytes(&too_many_i).is_err());

    let mut non_tri = mpm2_header(0, 1);
    push_lod_desc(&mut non_tri, 3, 4, 80, 0, 0);
    assert!(parse_baked_asset_bytes(&non_tri).is_err());
}

#[test]
fn mpm2_rejects_forward_and_self_joint_parents() {
    for bad_parent in [0i16, 1i16] {
        let mut skin = Vec::new();
        skin.extend_from_slice(&2u32.to_le_bytes()); // jcount = 2
        skin.extend_from_slice(&0u32.to_le_bytes()); // vcount = 0
        // Joint 0 with invalid parent (self=0 or forward=1).
        skin.extend_from_slice(&bad_parent.to_le_bytes());
        skin.extend_from_slice(&0u16.to_le_bytes());
        skin.resize(skin.len() + 64 + 12 + 16 + 12, 0);
        // Joint 1 with root parent -1.
        skin.extend_from_slice(&(-1i16).to_le_bytes());
        skin.extend_from_slice(&0u16.to_le_bytes());
        skin.resize(skin.len() + 64 + 12 + 16 + 12, 0);

        let mut asset = mpm2_header(0, 1);
        let skin_off = 80u32;
        asset[32..36].copy_from_slice(&skin_off.to_le_bytes());
        asset[36..40].copy_from_slice(&(skin.len() as u32).to_le_bytes());
        push_lod_desc(&mut asset, 0, 0, 80, 0, 0);
        asset.extend_from_slice(&skin);

        assert!(
            parse_baked_asset_bytes(&asset).is_err(),
            "parent={bad_parent} at joint 0 must be rejected"
        );
    }
}

#[test]
fn ktx2_rejects_zero_and_oversized_dimensions() {
    let mut backend = HeadlessRecorderBackend::new();
    let max_dim = backend.limits().max_texture_dimension_2d;
    // vkFormat 43 = R8G8B8A8_SRGB.
    for (w, h) in [
        (0, 4),
        (4, 0),
        (u32::MAX, 1),
        (max_dim + 1, 1),
        (1, max_dim + 1),
    ] {
        let bytes = build_minimal_ktx2(w, h, 43, &[0u8; 4]);
        assert!(
            load_ktx2_bytes(&mut backend, "bad", &bytes).is_err(),
            "expected KTX2 {w}x{h} to be rejected"
        );
    }
}

struct CapturingBackend {
    inner: HeadlessRecorderBackend,
    last_depth_write: Option<bool>,
}

impl GpuBackend for CapturingBackend {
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
        self.last_depth_write = desc.depth_stencil.map(|d| d.depth_write_enabled);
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
fn pipeline3d_disables_depth_write_when_alpha_blended() {
    let mut backend = CapturingBackend {
        inner: HeadlessRecorderBackend::new(),
        last_depth_write: None,
    };
    let opaque = Pipeline3D::new_with_config(
        &mut backend,
        TextureFormat::Rgba8UnormSrgb,
        mp_render_3d::DEFAULT_3D_SHADER,
        Pipeline3DConfig {
            alpha_blend: false,
            ..Default::default()
        },
    )
    .expect("opaque pipeline");
    assert_eq!(backend.last_depth_write, Some(true));
    opaque.destroy(&mut backend);

    let transparent = Pipeline3D::new_with_config(
        &mut backend,
        TextureFormat::Rgba8UnormSrgb,
        mp_render_3d::DEFAULT_3D_SHADER,
        Pipeline3DConfig {
            alpha_blend: true,
            ..Default::default()
        },
    )
    .expect("transparent pipeline");
    assert_eq!(backend.last_depth_write, Some(false));
    transparent.destroy(&mut backend);
}
