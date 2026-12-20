use mp_core::Color;
use mp_render_2d::{HeadlessRenderer, QuadInstance};

fn pixel(pixels: &[u8], x: usize, y: usize) -> &[u8] {
    &pixels[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4]
}

fn red_quad() -> QuadInstance {
    let red = [1.0, 0.0, 0.0, 1.0];
    QuadInstance::sdf_with_layer([32.0, 32.0], [16.0, 16.0], 0.0, 8.0, red, red, 0.0, 0.0)
}

#[test]
fn clip_rect_clips_screen_space_quads() {
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut quad = red_quad();
    quad.set_screen_space(true);
    quad.set_clip_rect(Some([0.0, 0.0, 24.0, 64.0]));
    h.render(Color::BLACK, &[quad], (64, 64), Default::default(), None);
    let pixels = h.read_rgba().unwrap();
    assert_eq!(pixel(&pixels, 20, 32), [255, 0, 0, 255]);
    assert_eq!(pixel(&pixels, 40, 32), [0, 0, 0, 255]);

    let mut quad = red_quad();
    quad.set_screen_space(true);
    h.render(Color::BLACK, &[quad], (64, 64), Default::default(), None);
    let pixels = h.read_rgba().unwrap();
    assert_eq!(pixel(&pixels, 40, 32), [255, 0, 0, 255]);
}
