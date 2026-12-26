//! Headless tests for binary `MPM1` mesh loading, textured 3D shading, and
//! alpha-blended 3D rendering.

use mp_core::Color;
use mp_render::{LoadOp, TextureFormat};
use mp_render_2d::HeadlessRenderer;
use mp_render_3d::camera::IDENTITY;
use mp_render_3d::{
    Camera3D, DepthOps3D, DirectionalLight, MESH_MAGIC, MESH_VERSION, Mesh3D, ObjectUniform,
    Pipeline3DConfig, Renderer3D, SceneUniform, Texture3D, cube, encode_mesh_bytes,
    load_mesh_bytes, parse_mesh_bytes,
};

#[test]
fn parse_mesh_bytes_rejects_corrupt_and_out_of_bounds_inputs() {
    assert!(parse_mesh_bytes(&[]).is_err());
    assert!(parse_mesh_bytes(b"NOPE\x01\0\0\0\x01\0\0\0\x01\0\0\0").is_err());

    let mut bad_ver = Vec::new();
    bad_ver.extend_from_slice(&MESH_MAGIC);
    bad_ver.extend_from_slice(&(MESH_VERSION + 1).to_le_bytes());
    bad_ver.extend_from_slice(&1u32.to_le_bytes());
    bad_ver.extend_from_slice(&1u32.to_le_bytes());
    assert!(parse_mesh_bytes(&bad_ver).is_err());

    let (verts, indices) = cube(0.5);
    let mut valid = encode_mesh_bytes(&verts, &indices).expect("encode");
    let round_trip = parse_mesh_bytes(&valid).expect("parse valid");
    assert_eq!(round_trip.vertices, verts);
    assert_eq!(round_trip.indices, indices);

    assert!(parse_mesh_bytes(&valid[..valid.len() - 1]).is_err());
    valid.push(0xAA);
    assert!(parse_mesh_bytes(&valid).is_err());
    valid.pop();

    let mut nan_bytes = valid.clone();
    nan_bytes[16..20].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(parse_mesh_bytes(&nan_bytes).is_err());

    let mut oob_bytes = valid;
    let last_idx = oob_bytes.len() - 4;
    oob_bytes[last_idx..].copy_from_slice(&999u32.to_le_bytes());
    assert!(parse_mesh_bytes(&oob_bytes).is_err());
}

#[test]
fn load_mesh_bytes_and_textured_checkerboard_render_distinct_texels() {
    let mut h = HeadlessRenderer::new(64, 64).expect("headless");
    let (verts, indices) = cube(1.0);
    let mpm = encode_mesh_bytes(&verts, &indices).expect("encode");
    let mesh = load_mesh_bytes(h.backend_mut(), &mpm).expect("load gpu mesh");

    let cfg = Pipeline3DConfig {
        alpha_blend: false,
        sample_count: 1,
        textured: true,
    };
    let mut r = Renderer3D::with_config(h.backend_mut(), TextureFormat::Rgba8UnormSrgb, cfg)
        .expect("textured 3d");
    let checker: [u8; 16] = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 255, 0, 255, 255, 0, 0, 255, //
    ];
    let tex = Texture3D::from_rgba(h.backend_mut(), 2, 2, &checker).expect("tex");
    r.set_texture(h.backend_mut(), &tex);
    r.set_mesh(h.backend_mut(), mesh);

    let cam = Camera3D::new([0.0, 0.0, 3.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 20.0);
    let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.3, 0.3, 0.3]);
    r.set_scene_uniform(SceneUniform::new(&cam, 1.0, &light));
    r.set_object_uniform(ObjectUniform::new(
        IDENTITY,
        [1.0, 1.0, 1.0, 1.0],
        16.0,
        0.0,
    ));

    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_frame_over(
            backend,
            cmd,
            target,
            64,
            64,
            LoadOp::Clear(Color::BLACK),
            DepthOps3D::CLEAR_DISCARD,
        );
    });
    let px = h.read_rgba().expect("read rgba");
    let mut saw_red = false;
    let mut saw_green = false;
    for p in px.as_chunks::<4>().0 {
        if p[0] > 180 && p[1] < 40 {
            saw_red = true;
        }
        if p[1] > 180 && p[0] < 40 {
            saw_green = true;
        }
    }
    assert!(saw_red && saw_green, "expected both red and green texels");
    tex.destroy(h.backend_mut());
    r.destroy(h.backend_mut());
}

#[test]
fn format_rebuild_retains_custom_texture_binding() {
    let mut h = HeadlessRenderer::new(64, 64).expect("headless");
    let cfg = Pipeline3DConfig {
        alpha_blend: false,
        sample_count: 1,
        textured: true,
    };
    let mut r = Renderer3D::with_config(h.backend_mut(), TextureFormat::Rgba8Unorm, cfg)
        .expect("textured 3d");
    let checker: [u8; 16] = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 255, 0, 255, 255, 0, 0, 255, //
    ];
    let tex = Texture3D::from_rgba(h.backend_mut(), 2, 2, &checker).expect("tex");
    r.set_texture(h.backend_mut(), &tex);
    let (verts, indices) = cube(1.0);
    let mesh = Mesh3D::from_raw(h.backend_mut(), &verts, &indices);
    r.set_mesh(h.backend_mut(), mesh);

    let cam = Camera3D::new([0.0, 0.0, 3.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 20.0);
    let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.3, 0.3, 0.3]);
    r.set_scene_uniform(SceneUniform::new(&cam, 1.0, &light));
    r.set_object_uniform(ObjectUniform::new(
        IDENTITY,
        [1.0, 1.0, 1.0, 1.0],
        16.0,
        0.0,
    ));

    r.rebuild_for_format(h.backend_mut(), TextureFormat::Rgba8UnormSrgb)
        .expect("format rebuild");
    assert_eq!(r.format(), TextureFormat::Rgba8UnormSrgb);

    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_frame_over(
            backend,
            cmd,
            target,
            64,
            64,
            LoadOp::Clear(Color::BLACK),
            DepthOps3D::CLEAR_DISCARD,
        );
    });
    let px = h.read_rgba().expect("read rgba");
    let mut saw_red = false;
    let mut saw_green = false;
    for p in px.as_chunks::<4>().0 {
        if p[0] > 180 && p[1] < 40 {
            saw_red = true;
        }
        if p[1] > 180 && p[0] < 40 {
            saw_green = true;
        }
    }
    assert!(
        saw_red && saw_green,
        "custom texture should survive format rebuild"
    );
    tex.destroy(h.backend_mut());
    r.destroy(h.backend_mut());
}

#[test]
fn alpha_blend_blends_3d_cube_over_background() {
    let mut h = HeadlessRenderer::new(64, 64).expect("headless");
    let cfg = Pipeline3DConfig {
        alpha_blend: true,
        sample_count: 1,
        textured: false,
    };
    let mut r = Renderer3D::with_config(h.backend_mut(), TextureFormat::Rgba8UnormSrgb, cfg)
        .expect("alpha 3d");
    let cam = Camera3D::new([0.0, 0.0, 3.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 20.0);
    let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.5, 0.5, 0.5]);
    r.set_scene_uniform(SceneUniform::new(&cam, 1.0, &light));
    r.set_object_uniform(ObjectUniform::new(
        IDENTITY,
        [1.0, 0.0, 0.0, 0.5],
        16.0,
        0.0,
    ));

    h.render_with(Color::rgb(0.0, 0.0, 1.0), |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_frame_over(
            backend,
            cmd,
            target,
            64,
            64,
            LoadOp::Load,
            DepthOps3D::CLEAR_DISCARD,
        );
    });
    let px = h.read_rgba().expect("read rgba");
    let i = ((32 * 64 + 32) * 4) as usize;
    assert!(
        px[i] > 80 && px[i + 2] > 80,
        "center pixel should blend red cube over blue background, got {:?}",
        &px[i..i + 4]
    );
    r.destroy(h.backend_mut());
}
