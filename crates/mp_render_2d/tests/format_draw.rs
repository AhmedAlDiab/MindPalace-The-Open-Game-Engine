use mp_core::Color;
use mp_render::{FrameContext, RenderPipeline};
use mp_render_2d::{CameraView, HeadlessRenderer, QuadInstance, RenderPipeline2D, Renderer2D};

#[test]
fn mismatched_draw_retains_shader_and_texture() {
    let mut h = HeadlessRenderer::new(8, 8).unwrap();
    let mut r = Renderer2D::new(
        &h.gpu().device,
        &h.gpu().queue,
        wgpu::TextureFormat::Rgba8Unorm,
    )
    .unwrap();
    let texture = mp_render_2d::atlas::Texture2D::from_rgba8(
        &h.gpu().device,
        &h.gpu().queue,
        1,
        1,
        &[255, 128, 0, 255],
        false,
        "distinctive",
    )
    .unwrap();
    let slot = r.register_texture(&h.gpu().device, &texture.view);
    let source = r.shader_source().replace(
        "return sampled * input.color_rgba;",
        "return sampled.bgra * input.color_rgba;",
    );
    assert_ne!(source, r.shader_source(), "shader replacement must apply");
    assert!(r.set_shader(&h.gpu().device, &source));
    h.render_with(Color::BLACK, |gpu, encoder, view, _, batch| {
        batch.clear();
        batch.push(QuadInstance::sprite(
            [0., 0.],
            [16., 16.],
            0.,
            [0., 0., 1., 1.],
            [1.; 4],
            slot,
            0.,
        ));
        let mut p = RenderPipeline2D::new(&mut r, batch, CameraView::default(), None);
        p.draw(&mut FrameContext {
            gpu,
            device: &gpu.device,
            queue: &gpu.queue,
            encoder,
            view,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            width: 8,
            height: 8,
            clear_this_pass: false,
            clear_color: Color::BLACK,
        });
    });
    assert_eq!(r.format(), wgpu::TextureFormat::Rgba8UnormSrgb);
    assert_eq!(r.shader_source(), source);
    assert!(
        h.read_rgba()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] == 0 && p[1] > 180 && p[1] < 195 && p[2] == 255 && p[3] == 255)
    );
}
