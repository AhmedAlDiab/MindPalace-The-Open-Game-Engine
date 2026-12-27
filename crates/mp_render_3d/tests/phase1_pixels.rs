//! Real-GPU headless pixel proofs for Roadmap §2.2 Phase 1:
//! Reverse-Z occlusion, 4× MSAA resolve, alpha-mask cutout + transparent sort,
//! hardware instancing, CSM directional shadows, and point + spot lighting.

use mp_core::Color;
use mp_render::{GpuBackend, LoadOp, TextureFormat};
use mp_render_2d::HeadlessRenderer;
use mp_render_3d::{
    Camera3D, CsmConfig, DepthOps3D, DirectionalLight, DirectionalLight3D, DrawItem3D, DrawList3D,
    InstanceData3D, LightRig3D, MaterialDesc3D, Mesh3D, ObjectUniform, PassKind3D,
    Pipeline3DConfig, PointLight3D, Renderer3D, SpotLight3D, Texture3D, WgslPreprocessor, cube,
};

fn model_trs(x: f32, y: f32, z: f32, sx: f32, sy: f32, sz: f32) -> [[f32; 4]; 4] {
    [
        [sx, 0.0, 0.0, 0.0],
        [0.0, sy, 0.0, 0.0],
        [0.0, 0.0, sz, 0.0],
        [x, y, z, 1.0],
    ]
}

fn px_at(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

#[test]
fn reverse_z_resolves_far_plane_occlusion() {
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    let mat = r
        .create_material(
            h.backend_mut(),
            MaterialDesc3D {
                specular_strength: 0.0,
                ..Default::default()
            },
        )
        .unwrap();
    let mesh = r.mesh().slice();
    let cam = Camera3D::new(
        [0.0, 0.0, 0.0],
        [0.0, 0.0, -1.0],
        [0.0, 1.0, 0.0],
        0.9,
        0.1,
        200.0,
    );
    let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.4, 0.4, 0.4]);

    let mut list = DrawList3D::new();
    // Draw closer red quad behind far blue check order: red MUST win at z=-40 vs blue at z=-40.8.
    list.push(DrawItem3D {
        mesh,
        material: mat,
        object: ObjectUniform::new(
            model_trs(0.0, 0.0, -40.8, 10.0, 10.0, 0.2),
            [0.0, 0.0, 1.0, 1.0],
            8.0,
            0.0,
        ),
        cast_shadows: false,
        depth_override: None,
    });
    list.push(DrawItem3D {
        mesh,
        material: mat,
        object: ObjectUniform::new(
            model_trs(0.0, 0.0, -40.0, 10.0, 10.0, 0.2),
            [1.0, 0.0, 0.0, 1.0],
            8.0,
            0.0,
        ),
        cast_shadows: false,
        depth_override: None,
    });

    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_list(
            backend,
            cmd,
            target,
            64,
            64,
            &cam,
            &light,
            &mut list,
            LoadOp::Clear(Color::BLACK),
            DepthOps3D::CLEAR_DISCARD,
        );
    });
    let rgba = h.read_rgba().unwrap();
    let c = px_at(&rgba, 64, 32, 32);
    assert!(
        c[0] > 160 && c[2] < 40,
        "closer red must win Reverse-Z, got {c:?}"
    );
    r.destroy(h.backend_mut());
}

#[test]
fn msaa_4x_resolve_renders_clean_edges() {
    let angle = 0.55_f32;
    let (s, c) = (angle.sin(), angle.cos());
    let rotated = [
        [c, s, 0.0, 0.0],
        [-s, c, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let render_with_samples = |sample_count: u32| -> Vec<u8> {
        let mut h = HeadlessRenderer::new(64, 64).unwrap();
        let cfg = Pipeline3DConfig {
            sample_count,
            ..Default::default()
        };
        let mut r =
            Renderer3D::with_config(h.backend_mut(), TextureFormat::Rgba8UnormSrgb, cfg).unwrap();
        let mat = r
            .create_material(
                h.backend_mut(),
                MaterialDesc3D {
                    specular_strength: 0.0,
                    ..Default::default()
                },
            )
            .unwrap();
        let mesh = r.mesh().slice();
        let cam = Camera3D::new([0.0, 0.0, 4.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 30.0);
        // Bright flat front-facing lighting so interior pixels saturate near 255.
        let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]);
        let mut list = DrawList3D::new();
        list.push(DrawItem3D {
            mesh,
            material: mat,
            object: ObjectUniform::new(rotated, [1.0, 1.0, 1.0, 1.0], 16.0, 0.0),
            cast_shadows: false,
            depth_override: None,
        });
        h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
            r.begin_frame();
            r.draw_list(
                backend,
                cmd,
                target,
                64,
                64,
                &cam,
                &light,
                &mut list,
                LoadOp::Clear(Color::BLACK),
                DepthOps3D::CLEAR_DISCARD,
            );
        });
        let rgba = h.read_rgba().unwrap();
        r.destroy(h.backend_mut());
        rgba
    };

    let rgba_1x = render_with_samples(1);
    let rgba_4x = render_with_samples(4);
    let count_partial = |buf: &[u8]| {
        buf.as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 10 && p[0] < 245)
            .count()
    };
    let partial_1x = count_partial(&rgba_1x);
    let partial_4x = count_partial(&rgba_4x);
    assert_eq!(
        partial_1x, 0,
        "1x unlit rotated quad should have binary edge coverage, got {partial_1x} intermediate pixels"
    );
    assert!(
        partial_4x > 0,
        "4x MSAA resolve must produce partial-coverage edge pixels"
    );
}

#[test]
fn hardware_instancing_draws_distinct_positions_and_colors() {
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    let mat = r
        .create_material(
            h.backend_mut(),
            MaterialDesc3D {
                specular_strength: 0.0,
                ..Default::default()
            },
        )
        .unwrap();
    let mesh = r.mesh().slice();
    let cam = Camera3D::new([0.0, 0.0, 8.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 30.0);
    let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.3, 0.3, 0.3]);
    let instances = [
        InstanceData3D::new(
            model_trs(-2.0, 0.0, 0.0, 0.8, 0.8, 0.8),
            [1.0, 0.0, 0.0, 1.0],
        ),
        InstanceData3D::new(
            model_trs(2.0, 0.0, 0.0, 0.8, 0.8, 0.8),
            [0.0, 1.0, 0.0, 1.0],
        ),
    ];
    let mut list = DrawList3D::new();
    list.push_instanced(mesh, mat, &instances, [0.0; 3], false);
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_list(
            backend,
            cmd,
            target,
            64,
            64,
            &cam,
            &light,
            &mut list,
            LoadOp::Clear(Color::BLACK),
            DepthOps3D::CLEAR_DISCARD,
        );
    });
    let rgba = h.read_rgba().unwrap();
    let left = px_at(&rgba, 64, 15, 32);
    let right = px_at(&rgba, 64, 49, 32);
    assert!(
        left[0] > 160 && left[1] < 40,
        "left instance red, got {left:?}"
    );
    assert!(
        right[1] > 160 && right[0] < 40,
        "right instance green, got {right:?}"
    );
    r.destroy(h.backend_mut());
}

#[test]
fn alpha_mask_cutout_and_transparent_sorting_render_expected_pixels() {
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    // 2x2 texture: transparent left half, opaque white right half.
    let cutout_px: [u8; 16] = [
        255, 255, 255, 0, 255, 255, 255, 255, //
        255, 255, 255, 0, 255, 255, 255, 255, //
    ];
    let tex = Texture3D::from_rgba(h.backend_mut(), 2, 2, &cutout_px).unwrap();
    let mat_mask = r
        .create_material(
            h.backend_mut(),
            MaterialDesc3D {
                pass: PassKind3D::AlphaMask,
                alpha_cutoff: 0.5,
                specular_strength: 0.0,
                base_color_texture: Some((tex.id, tex.sampler)),
                ..Default::default()
            },
        )
        .unwrap();
    let mat_trans = r
        .create_material(
            h.backend_mut(),
            MaterialDesc3D {
                pass: PassKind3D::Transparent,
                specular_strength: 0.0,
                base_color: [1.0, 1.0, 1.0, 0.5],
                ..Default::default()
            },
        )
        .unwrap();
    let (verts, idxs) = cube(1.0);
    let cube_mesh = Mesh3D::from_raw(h.backend_mut(), &verts, &idxs);
    let cam = Camera3D::new([0.0, 0.0, 4.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 30.0);
    let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.5, 0.5, 0.5]);

    let mut list = DrawList3D::new();
    list.push(DrawItem3D {
        mesh: cube_mesh.slice(),
        material: mat_mask,
        object: ObjectUniform::new(
            model_trs(0.0, 0.0, 0.0, 1.2, 1.2, 0.1),
            [0.0, 1.0, 0.0, 1.0],
            8.0,
            0.0,
        ),
        cast_shadows: false,
        depth_override: None,
    });
    // Transparent red overlay pushed over the scene.
    list.push(DrawItem3D {
        mesh: cube_mesh.slice(),
        material: mat_trans,
        object: ObjectUniform::new(
            model_trs(0.0, 0.0, 1.0, 1.2, 1.2, 0.1),
            [1.0, 0.0, 0.0, 1.0],
            8.0,
            0.0,
        ),
        cast_shadows: false,
        depth_override: None,
    });
    h.render_with(Color::rgb(0.0, 0.0, 1.0), |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_list(
            backend,
            cmd,
            target,
            64,
            64,
            &cam,
            &light,
            &mut list,
            LoadOp::Clear(Color::rgb(0.0, 0.0, 1.0)),
            DepthOps3D::CLEAR_DISCARD,
        );
    });
    let rgba = h.read_rgba().unwrap();
    let left_mid = px_at(&rgba, 64, 24, 32);
    let right_mid = px_at(&rgba, 64, 40, 32);
    // Right side blends red over green; left side discards green cutout so red blends over blue.
    assert!(
        right_mid[0] > 80 && right_mid[1] > 80,
        "right blended red+green, got {right_mid:?}"
    );
    assert!(
        left_mid[0] > 80 && left_mid[2] > 80 && left_mid[1] < 40,
        "left discarded mask -> red+blue, got {left_mid:?}"
    );
    cube_mesh.destroy(h.backend_mut());
    tex.destroy(h.backend_mut());
    r.destroy(h.backend_mut());
}

#[test]
fn csm_directional_shadow_and_point_spot_lights_shade_pixels() {
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    let mat = r
        .create_material(
            h.backend_mut(),
            MaterialDesc3D {
                specular_strength: 0.0,
                ..Default::default()
            },
        )
        .unwrap();
    let mesh = r.mesh().slice();
    let cam = Camera3D::new(
        [0.0, 6.0, 6.0],
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        0.9,
        0.1,
        40.0,
    );
    let dir_light = DirectionalLight3D {
        direction: [0.0, -1.0, 0.0],
        color: [1.0, 1.0, 1.0],
        intensity: 1.0,
        ambient: [0.08, 0.08, 0.08],
        csm: CsmConfig {
            enabled: true,
            cascade_count: 3,
            cascade_resolution: 256,
            shadow_distance: 25.0,
            ..Default::default()
        },
    };
    let mut rig = LightRig3D::new();
    rig.push_point(PointLight3D {
        position: [-3.0, 1.5, 0.0],
        range: 6.0,
        color: [0.0, 0.0, 1.0],
        intensity: 2.0,
    });
    rig.push_spot(SpotLight3D {
        position: [3.0, 2.5, 0.0],
        direction: [0.0, -1.0, 0.0],
        range: 6.0,
        color: [0.0, 1.0, 0.0],
        intensity: 2.0,
        inner_cone_rad: 0.25,
        outer_cone_rad: 0.55,
    });

    let mut list = DrawList3D::new();
    // Flat ground receiver.
    list.push(DrawItem3D {
        mesh,
        material: mat,
        object: ObjectUniform::new(
            model_trs(0.0, -0.5, 0.0, 6.0, 0.2, 6.0),
            [0.8, 0.8, 0.8, 1.0],
            16.0,
            0.0,
        ),
        cast_shadows: true,
        depth_override: None,
    });
    // Floating occluder directly over center (0, 0, 0).
    list.push(DrawItem3D {
        mesh,
        material: mat,
        object: ObjectUniform::new(
            model_trs(0.0, 2.0, 0.0, 0.8, 0.2, 0.8),
            [0.9, 0.2, 0.2, 1.0],
            16.0,
            0.0,
        ),
        cast_shadows: true,
        depth_override: None,
    });

    let mut render_lit = |csm_enabled: bool, rig: &LightRig3D| -> Vec<u8> {
        let mut dl = dir_light;
        dl.csm.enabled = csm_enabled;
        h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
            r.begin_frame();
            r.draw_list_lit(
                backend,
                cmd,
                target,
                64,
                64,
                &cam,
                &dl,
                rig,
                &mut list,
                LoadOp::Clear(Color::BLACK),
                DepthOps3D::CLEAR_DISCARD,
            );
        });
        h.read_rgba().unwrap()
    };
    let empty_rig = LightRig3D::new();
    let rgba = render_lit(true, &rig);
    let rgba_no_shadow = render_lit(false, &rig);
    let rgba_no_lights = render_lit(true, &empty_rig);
    // Sample left (point-lit blue), right (spot-lit green), and center-front (shadowed vs A/B unshadowed).
    let left_pt = px_at(&rgba, 64, 14, 38);
    let left_unlit = px_at(&rgba_no_lights, 64, 14, 38);
    let right_sp = px_at(&rgba, 64, 50, 38);
    let right_unlit = px_at(&rgba_no_lights, 64, 50, 38);
    let shadowed = px_at(&rgba, 64, 32, 34);
    let unshadowed = px_at(&rgba_no_shadow, 64, 32, 34);
    assert!(
        left_pt[2] > left_pt[0] && left_pt[2] > left_unlit[2],
        "point light should brighten blue channel at same pixel: lit={left_pt:?} unlit={left_unlit:?}"
    );
    assert!(
        right_sp[1] > right_sp[0] && right_sp[1] > right_unlit[1],
        "spot light should brighten green channel at same pixel: lit={right_sp:?} unlit={right_unlit:?}"
    );
    assert!(
        shadowed[0] < unshadowed[0] && shadowed[1] < unshadowed[1],
        "CSM shadow must darken same receiver pixel: shadowed={shadowed:?} unshadowed={unshadowed:?}"
    );
    r.destroy(h.backend_mut());
}

#[test]
fn wgsl_include_error_remaps_to_original_file_and_line() {
    let mut pp = WgslPreprocessor::new();
    pp.register(
        "bad.wgsl",
        "fn ok() -> f32 { return 1.0; }\nfn boom() -> f32 { return nope; }",
    );
    let res = pp.preprocess("root.wgsl", "#include \"bad.wgsl\"").unwrap();
    let h = HeadlessRenderer::new(8, 8).unwrap();
    let err = h
        .backend()
        .validate_wgsl("remap-test", &res.source)
        .expect_err("real GPU validator must reject unresolved identifier");
    let mapped = res.source_map.remap_diagnostic(&err.to_string());
    assert!(
        mapped.contains("bad.wgsl:2"),
        "expected real GPU error mapped to bad.wgsl:2, raw={err}, mapped={mapped}"
    );
}
