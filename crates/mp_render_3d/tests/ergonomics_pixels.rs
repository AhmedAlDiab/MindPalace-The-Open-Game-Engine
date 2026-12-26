//! Headless pixel & math proofs for C2 3D renderer ergonomics:
//! packed vertex color, `Mesh3D::upload`, orthographic camera, and `draw_frame_over`.

use mp_core::Color;
use mp_render::{LoadOp, TextureFormat};
use mp_render_2d::HeadlessRenderer;
use mp_render_3d::camera::IDENTITY;
use mp_render_3d::{
    Camera3D, DepthOps3D, DirectionalLight, Mesh3D, ObjectUniform, Renderer3D, SceneUniform, cube,
    orthographic,
};

fn render_cube(r: &mut Renderer3D, h: &mut HeadlessRenderer, clear: Color, load: bool) -> Vec<u8> {
    let color_load = if load {
        LoadOp::Load
    } else {
        LoadOp::Clear(clear)
    };
    h.render_with(clear, |backend, cmd, target, _, _| {
        r.begin_frame();
        r.draw_frame_over(
            backend,
            cmd,
            target,
            64,
            64,
            color_load,
            DepthOps3D::CLEAR_STORE,
        );
    });
    h.read_rgba().expect("read rgba")
}

#[test]
fn vertex_color_tints_rendered_pixels() {
    let mut h = HeadlessRenderer::new(64, 64).expect("headless");
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).expect("3d");
    let cam = Camera3D::new([0.0, 0.0, 4.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 20.0);
    let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.2, 0.2, 0.2]);
    r.set_scene_uniform(SceneUniform::new(&cam, 1.0, &light));
    r.set_object_uniform(ObjectUniform::new(
        IDENTITY,
        [1.0, 1.0, 1.0, 1.0],
        16.0,
        0.0,
    ));

    let (mut verts, indices) = cube(1.0);
    for v in &mut verts {
        v.color = [255, 0, 0, 255];
    }
    let mesh = Mesh3D::from_raw(h.backend_mut(), &verts, &indices);
    r.set_mesh(h.backend_mut(), mesh);
    let px = render_cube(&mut r, &mut h, Color::BLACK, false);
    let i = ((32 * 64 + 32) * 4) as usize;
    assert!(
        px[i] > 180 && px[i + 1] < 40 && px[i + 2] < 40,
        "center pixel should be tinted red, got {:?}",
        &px[i..i + 4]
    );
    r.destroy(h.backend_mut());
}

#[test]
fn mesh_upload_validates_and_grows_by_power_of_two() {
    let mut h = HeadlessRenderer::new(16, 16).expect("headless");
    let (verts, indices) = cube(0.5);
    let mut mesh = Mesh3D::from_raw(h.backend_mut(), &verts[..3], &[0, 1, 2]);

    assert!(mesh.upload(h.backend_mut(), &[], &[0]).is_err());
    assert!(mesh.upload(h.backend_mut(), &verts[..3], &[]).is_err());
    assert!(
        mesh.upload(h.backend_mut(), &verts[..3], &[0, 1, 3])
            .is_err()
    );

    mesh.upload(h.backend_mut(), &verts[..3], &[0, 1, 2])
        .expect("in-place upload");
    assert_eq!(mesh.vertex_capacity(), 3);
    assert_eq!(mesh.index_capacity(), 3);

    mesh.upload(h.backend_mut(), &verts, &indices)
        .expect("grow upload");
    assert_eq!(mesh.vertex_count, 24);
    assert_eq!(mesh.index_count, 36);
    assert_eq!(mesh.vertex_capacity(), 32);
    assert_eq!(mesh.index_capacity(), 64);
    mesh.destroy(h.backend_mut());
}

#[test]
fn orthographic_projection_handles_degenerate_and_preserves_size() {
    assert_eq!(orthographic(1.0, 1.0, -1.0, 1.0, 0.1, 10.0), IDENTITY);
    assert_eq!(orthographic(-1.0, 1.0, 1.0, 1.0, 0.1, 10.0), IDENTITY);
    assert_eq!(orthographic(-1.0, 1.0, -1.0, 1.0, 5.0, 5.0), IDENTITY);
    assert_eq!(orthographic(f32::NAN, 1.0, -1.0, 1.0, 0.1, 10.0), IDENTITY);

    let m = orthographic(-2.0, 2.0, -2.0, 2.0, 1.0, 11.0);
    let near_z = -m[2][2] + m[3][2];
    let far_z = m[2][2] * -11.0 + m[3][2];
    assert!(near_z.abs() < 1e-5, "near_z={near_z}");
    assert!((far_z - 1.0).abs() < 1e-5, "far_z={far_z}");

    let count_lit = |z: f32| -> usize {
        let mut h = HeadlessRenderer::new(64, 64).expect("headless");
        let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).expect("3d");
        let cam = Camera3D::orthographic([0.0, 0.0, z], [0.0; 3], [0.0, 1.0, 0.0], 2.0, 0.1, 40.0);
        let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.3, 0.3, 0.3]);
        r.set_scene_uniform(SceneUniform::new(&cam, 1.0, &light));
        r.set_object_uniform(ObjectUniform::new(
            IDENTITY,
            [0.9, 0.9, 0.9, 1.0],
            16.0,
            0.0,
        ));
        let px = render_cube(&mut r, &mut h, Color::BLACK, false);
        r.destroy(h.backend_mut());
        px.as_chunks::<4>().0.iter().filter(|p| p[0] > 20).count()
    };
    assert_eq!(count_lit(4.0), count_lit(12.0));
}

#[test]
fn draw_frame_over_preserves_precleared_background() {
    let mut h = HeadlessRenderer::new(64, 64).expect("headless");
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).expect("3d");
    let cam = Camera3D::new([0.0, 0.0, 6.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 20.0);
    let light = DirectionalLight::new([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.2, 0.2, 0.2]);
    r.set_scene_uniform(SceneUniform::new(&cam, 1.0, &light));
    r.set_object_uniform(ObjectUniform::new(
        IDENTITY,
        [1.0, 0.8, 0.2, 1.0],
        16.0,
        0.0,
    ));

    let px = render_cube(&mut r, &mut h, Color::rgb(0.0, 0.5, 0.5), true);
    let corner = &px[0..4];
    let center = &px[((32 * 64 + 32) * 4) as usize..((32 * 64 + 32) * 4) as usize + 4];
    assert!(
        corner[1] > 100 && corner[2] > 100 && corner[0] < 30,
        "corner should keep teal clear, got {corner:?}"
    );
    assert!(
        center[0] > 150 && center[1] > 100 && center[2] < 160 && center[0] > center[2],
        "center should show warm cube, got {center:?}"
    );
    r.destroy(h.backend_mut());
}
