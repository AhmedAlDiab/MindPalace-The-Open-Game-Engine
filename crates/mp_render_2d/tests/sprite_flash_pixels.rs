//! Pixel-readback test for sprite hit-flash blend (`flash_color` in `border_color`).

use mp_render_2d::{CameraView, HeadlessRenderer, QuadInstance};

fn render_sprite(flash: [f32; 4]) -> Vec<u8> {
    let (width, height) = (32u32, 32u32);
    let mut renderer = HeadlessRenderer::new(width, height).expect("headless renderer");
    let mut quad = QuadInstance::sprite(
        [16.0, 16.0],
        [16.0, 16.0],
        0.0,
        [0.0, 0.0, 1.0, 1.0],
        [0.8, 0.1, 0.1, 1.0],
        0,
        0.0,
    );
    quad.set_flash_color(flash);
    renderer.render(
        mp_core::Color::new(0.0, 0.0, 0.0, 1.0),
        &[quad],
        (width, height),
        CameraView::centered_on((width, height)),
        None,
    );
    renderer.read_rgba().expect("read rgba")
}

#[test]
fn sprite_flash_color_blends_to_white_silhouette_and_zero_is_unchanged() {
    let normal = render_sprite([0.0, 0.0, 0.0, 0.0]);
    let white = render_sprite([1.0, 1.0, 1.0, 1.0]);
    let center = (16 * 32 + 16) * 4;
    // Normal sprite retains reddish tint (R > G, R > B).
    assert!(normal[center] > normal[center + 1] + 50);
    // Full white flash renders a solid white silhouette preserving alpha.
    assert!(white[center] >= 250 && white[center + 1] >= 250 && white[center + 2] >= 250);
    assert_eq!(white[center + 3], normal[center + 3]);
    // Background corner stays untouched.
    assert_eq!(&white[0..4], &normal[0..4]);
}
