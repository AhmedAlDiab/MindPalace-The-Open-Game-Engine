use mp_core::{Mat4, Quat};
use mp_render::{
    BindGroupLayoutEntryDesc, BindingType, HeadlessRecorderBackend, ShaderStage, TextureFormat,
};
use mp_render_3d::shader_modules::{LIT_SKINNED_WGSL, assemble_builtin_shader};
use mp_render_3d::{
    AnimationChannel3D, AnimationClip3D, ChannelPath3D, Interpolation3D, Joint3D, MorphTarget3D,
    Skeleton3D, SkeletonPose3D, SkinUniformRing, Vertex3D, apply_morph_weights, eval_skin_matrices,
    load_ktx2_bytes, parse_baked_asset_bytes, sample_clip_into,
};

#[test]
fn skinning_and_animation_are_deterministic() {
    let skeleton = Skeleton3D {
        joints: vec![
            Joint3D {
                parent: -1,
                inverse_bind: Mat4::IDENTITY.to_cols_array_2d(),
                rest_translation: [0.0, 0.0, 0.0],
                rest_rotation: Quat::IDENTITY.to_array(),
                rest_scale: [1.0, 1.0, 1.0],
            },
            Joint3D {
                parent: 0,
                inverse_bind: Mat4::from_translation(mp_core::Vec3::new(0.0, -1.0, 0.0))
                    .to_cols_array_2d(),
                rest_translation: [0.0, 1.0, 0.0],
                rest_rotation: Quat::IDENTITY.to_array(),
                rest_scale: [1.0, 1.0, 1.0],
            },
        ],
    };
    let clip = AnimationClip3D {
        name: "wave".to_owned(),
        duration_secs: 1.0,
        channels: vec![
            AnimationChannel3D {
                target_index: 1,
                path: ChannelPath3D::Translation,
                interpolation: Interpolation3D::Linear,
                times: vec![0.0, 1.0],
                values: vec![0.0, 1.0, 0.0, 0.0, 3.0, 0.0],
            },
            AnimationChannel3D {
                target_index: 0,
                path: ChannelPath3D::MorphWeights,
                interpolation: Interpolation3D::Linear,
                times: vec![0.0, 1.0],
                values: vec![0.0, 1.0],
            },
        ],
    };
    let mut pose = SkeletonPose3D::from_skeleton(&skeleton);
    let mut weights = [0.0f32; 1];
    sample_clip_into(&clip, 0.5, true, &mut pose, &mut weights);
    eval_skin_matrices(&skeleton, &mut pose);
    assert!((pose.translations[1][1] - 2.0).abs() < 1e-5);
    assert!((weights[0] - 0.5).abs() < 1e-5);
    // Child skin matrix translates by +1.0 (world 2.0 - bind 1.0).
    assert!((pose.uniform.joints[1][3][1] - 1.0).abs() < 1e-5);
}

#[test]
fn morph_blending_displaces_positions_and_renormalizes_normals() {
    let base = vec![Vertex3D::new([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0])];
    let targets = vec![MorphTarget3D {
        position_deltas: vec![[0.0, 2.0, 0.0]],
        normal_deltas: vec![[1.0, 0.0, 0.0]],
    }];
    let mut scratch = Vec::with_capacity(1);
    apply_morph_weights(&base, &targets, &[0.5], &mut scratch);
    assert!((scratch[0].position[1] - 1.0).abs() < 1e-5);
    let n = scratch[0].normal;
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    assert!((len - 1.0).abs() < 1e-5);
}

#[test]
fn skinned_wgsl_assembles_and_skin_ring_advances_offsets() {
    let assembled = assemble_builtin_shader("lit_skinned.wgsl", LIT_SKINNED_WGSL)
        .expect("LIT_SKINNED_WGSL preprocess");
    assert!(assembled.source.contains("var<uniform> skin: SkinUniform"));

    let mut backend = HeadlessRecorderBackend::new();
    let layout = mp_render::GpuBackend::create_bind_group_layout(
        &mut backend,
        "skin_layout",
        &[BindGroupLayoutEntryDesc {
            binding: 0,
            visibility: ShaderStage::VERTEX,
            ty: BindingType::UniformBuffer {
                has_dynamic_offset: true,
                min_binding_size: 4096,
            },
        }],
    )
    .unwrap();
    let mut ring = SkinUniformRing::new(&mut backend, layout, 4).unwrap();
    ring.begin_frame();
    let off0 = ring
        .push(&backend, &mp_render_3d::SkinUniform::default())
        .unwrap();
    let off1 = ring
        .push(&backend, &mp_render_3d::SkinUniform::default())
        .unwrap();
    assert_eq!(off0, 0);
    assert_eq!(off1 as u64, ring.stride);
    ring.begin_frame();
    let off_reset = ring
        .push(&backend, &mp_render_3d::SkinUniform::default())
        .unwrap();
    assert_eq!(off_reset, 0);
    ring.destroy(&mut backend);
}

#[test]
fn ktx2_loader_uploads_uncompressed_and_rejects_unsupported_compressed() {
    let mut backend = HeadlessRecorderBackend::new();
    let rgba = vec![255u8; 4 * 4 * 4];
    // Build minimal KTX2 v2 R8G8B8A8_SRGB container (80 header + 24 level + 28 DFD + 64 data).
    let mut ktx = Vec::new();
    ktx.extend_from_slice(&[
        0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
    ]);
    ktx.extend_from_slice(&43u32.to_le_bytes()); // VK_FORMAT_R8G8B8A8_SRGB
    ktx.extend_from_slice(&1u32.to_le_bytes());
    ktx.extend_from_slice(&4u32.to_le_bytes());
    ktx.extend_from_slice(&4u32.to_le_bytes());
    ktx.extend_from_slice(&0u32.to_le_bytes());
    ktx.extend_from_slice(&0u32.to_le_bytes());
    ktx.extend_from_slice(&1u32.to_le_bytes());
    ktx.extend_from_slice(&1u32.to_le_bytes());
    ktx.extend_from_slice(&0u32.to_le_bytes());
    ktx.extend_from_slice(&104u32.to_le_bytes()); // dfdOffset
    ktx.extend_from_slice(&28u32.to_le_bytes()); // dfdLength
    ktx.extend_from_slice(&[0u8; 24]); // kvd + sgd
    ktx.extend_from_slice(&132u64.to_le_bytes()); // level offset
    ktx.extend_from_slice(&(rgba.len() as u64).to_le_bytes());
    ktx.extend_from_slice(&(rgba.len() as u64).to_le_bytes());
    ktx.extend_from_slice(&28u32.to_le_bytes());
    ktx.extend_from_slice(&0u16.to_le_bytes());
    ktx.extend_from_slice(&0u16.to_le_bytes());
    ktx.extend_from_slice(&2u16.to_le_bytes());
    ktx.extend_from_slice(&24u16.to_le_bytes());
    ktx.extend_from_slice(&[1, 0, 2, 0, 0, 0, 0, 0]);
    ktx.extend_from_slice(&[0u8; 8]);
    ktx.extend_from_slice(&rgba);

    let loaded = load_ktx2_bytes(&mut backend, "test.ktx2", &ktx).expect("KTX2 upload");
    assert_eq!(loaded.format, TextureFormat::Rgba8UnormSrgb);
    assert_eq!((loaded.width, loaded.height), (4, 4));
    assert!(parse_baked_asset_bytes(&[0u8; 4]).is_err());

    // Compressed BC7_SRGB_BLOCK (vkFormat = 146) must be rejected on a real GPU backend without BC features.
    let mut gpu = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
    let mut ktx_bc7 = ktx.clone();
    ktx_bc7[12..16].copy_from_slice(&146u32.to_le_bytes());
    let bc_err = load_ktx2_bytes(gpu.backend_mut(), "bc7.ktx2", &ktx_bc7).unwrap_err();
    assert!(
        bc_err.contains("does not support compressed KTX2"),
        "unexpected BC7 error: {bc_err}"
    );

    // Supercompressed KTX2 (BasisLZ = 1, Zstd = 2) must be rejected before uploading raw bytes.
    for scheme in [1u32, 2u32] {
        let mut ktx_sc = ktx.clone();
        ktx_sc[44..48].copy_from_slice(&scheme.to_le_bytes());
        let sc_err = load_ktx2_bytes(&mut backend, "sc.ktx2", &ktx_sc).unwrap_err();
        assert!(
            sc_err.contains("supercompression"),
            "unexpected supercompression error for scheme {scheme}: {sc_err}"
        );
    }
}

#[test]
fn mpm2_rejects_malformed_skin_morph_and_anim_sections() {
    let build_mpm2 = |flags: u32, payload: &[u8]| -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"MPM2");
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&flags.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // lod_count
        b.extend_from_slice(payload);
        b
    };
    // Truncated skin section (FLAG_HAS_SKIN = 2).
    assert!(parse_baked_asset_bytes(&build_mpm2(2, &[1, 0, 0, 0])).is_err());
    // Oversized joint count (65 > MAX_SKIN_JOINTS).
    let mut bad_skin = Vec::new();
    bad_skin.extend_from_slice(&65u32.to_le_bytes());
    bad_skin.extend_from_slice(&0u32.to_le_bytes());
    assert!(parse_baked_asset_bytes(&build_mpm2(2, &bad_skin)).is_err());
    // Truncated morph section (FLAG_HAS_MORPHS = 4).
    let mut bad_morph = Vec::new();
    bad_morph.extend_from_slice(&1u32.to_le_bytes());
    bad_morph.extend_from_slice(&2u32.to_le_bytes());
    assert!(parse_baked_asset_bytes(&build_mpm2(4, &bad_morph)).is_err());
    // Bogus huge animation clip count (FLAG_HAS_ANIMATIONS = 8).
    let mut bad_anim = Vec::new();
    bad_anim.extend_from_slice(&999_999u32.to_le_bytes());
    assert!(parse_baked_asset_bytes(&build_mpm2(8, &bad_anim)).is_err());
}

#[test]
fn sample_clip_uses_declared_morph_stride_when_output_buffer_differs() {
    let skeleton = Skeleton3D { joints: Vec::new() };
    let clip = AnimationClip3D {
        name: "morph_stride".to_owned(),
        duration_secs: 1.0,
        channels: vec![AnimationChannel3D {
            target_index: 0,
            path: ChannelPath3D::MorphWeights,
            interpolation: Interpolation3D::Linear,
            times: vec![0.0, 1.0],
            // Declared stride = 3 morph targets per keyframe.
            values: vec![0.0, 1.0, 2.0, 1.0, 3.0, 4.0],
        }],
    };
    assert_eq!(clip.channels[0].morph_target_count(), 3);
    let mut pose = SkeletonPose3D::from_skeleton(&skeleton);
    // Caller provides only 2 slots; channel must still stride by 3.
    let mut weights = [0.0f32; 2];
    sample_clip_into(&clip, 0.5, false, &mut pose, &mut weights);
    assert!((weights[0] - 0.5).abs() < 1e-5);
    assert!((weights[1] - 2.0).abs() < 1e-5);
}
