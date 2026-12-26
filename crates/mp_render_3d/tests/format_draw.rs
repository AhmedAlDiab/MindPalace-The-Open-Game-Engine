use mp_core::Color;
use mp_render::{FrameContext, RenderPipeline, TextureFormat};
use mp_render_2d::HeadlessRenderer;
use mp_render_3d::{Mesh3D, Renderer3D, cube};

#[test]
fn mismatched_draw_retains_mesh_and_uniforms() {
    let mut h = HeadlessRenderer::new(32, 32).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8Unorm).unwrap();
    let (vertices, indices) = cube(0.75);
    let mesh = Mesh3D::from_raw(h.backend_mut(), &vertices, &indices);
    r.set_mesh(h.backend_mut(), mesh);
    let vertex_buffer = r.mesh().vertex_buffer;
    let mut object = *r.object_uniform();
    object.base_color = [1., 0., 0., 1.];
    r.set_object_uniform(object);
    let mut scene = *r.scene_uniform();
    scene.ambient = [0.75, 0.1, 0.2, 0.];
    scene.light_color = [0.; 4];
    r.set_scene_uniform(scene);
    h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
        r.draw(&mut FrameContext {
            backend,
            cmd,
            target,
            format: TextureFormat::Rgba8UnormSrgb,
            width: 32,
            height: 32,
            clear_this_pass: true,
            clear_color: Color::BLACK,
        });
    });
    assert_eq!(r.format(), TextureFormat::Rgba8UnormSrgb);
    assert_eq!(r.mesh().vertex_buffer, vertex_buffer);
    assert_eq!(
        bytemuck::bytes_of(r.scene_uniform()),
        bytemuck::bytes_of(&scene)
    );
    assert_eq!(
        bytemuck::bytes_of(r.object_uniform()),
        bytemuck::bytes_of(&object)
    );
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 200 && p[1] == 0 && p[2] == 0)
    );
    r.destroy(h.backend_mut());
}

#[test]
fn failed_format_rebuild_honors_clear_ownership() {
    let mut h = HeadlessRenderer::new(8, 8).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).unwrap();
    let mesh = r.mesh().vertex_buffer;
    for (first, expected) in [(true, [0, 255, 0, 255]), (false, [255, 0, 0, 255])] {
        h.render_with(Color::rgb(1., 0., 0.), |backend, cmd, target, _, _| {
            r.draw(&mut FrameContext {
                backend,
                cmd,
                target,
                format: TextureFormat::Depth24Plus,
                width: 8,
                height: 8,
                clear_this_pass: first,
                clear_color: Color::rgb(0., 1., 0.),
            });
        });
        assert!(
            h.read_rgba()
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == expected)
        );
        assert_eq!(r.format(), TextureFormat::Rgba8UnormSrgb);
        assert_eq!(r.mesh().vertex_buffer, mesh);
    }
    r.destroy(h.backend_mut());
}
