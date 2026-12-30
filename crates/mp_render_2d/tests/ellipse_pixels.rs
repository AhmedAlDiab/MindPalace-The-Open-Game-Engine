use mp_render_2d::{CameraView, HeadlessRenderer, QUAD_SDF_SHAPE_ELLIPSE, QuadInstance};

#[test]
fn non_square_ellipse_renders_horizontal_pixels_without_vertical_bleed() {
    let width = 240u32;
    let height = 120u32;
    let mut renderer = HeadlessRenderer::new(width, height).expect("headless renderer");
    let mut quad = QuadInstance::sdf(
        [120.0, 60.0],
        [100.0, 30.0],
        0.0,
        0.0,
        [1.0, 0.0, 0.0, 1.0],
        [0.0; 4],
        0.0,
    );
    quad.set_sdf_shape(QUAD_SDF_SHAPE_ELLIPSE);
    renderer.render(
        mp_core::Color::new(0.0, 0.0, 0.0, 1.0),
        &[quad],
        (width, height),
        CameraView::centered_on((width, height)),
        None,
    );
    let rgba = renderer.read_rgba().expect("read rgba");
    let pixel = |x: u32, y: u32| -> [u8; 4] {
        let idx = ((y * width + x) * 4) as usize;
        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
    };

    // Center and far-horizontal interior pixels are red.
    assert!(pixel(120, 60)[0] > 200);
    assert!(pixel(200, 60)[0] > 200);
    // Above the minor semi-axis (y = 20, i.e. 40px from center > 30px ry) stays black.
    assert!(pixel(120, 20)[0] < 10);
    // Corner inside bounding box (210, 35) lies outside ellipse.
    assert!(pixel(210, 35)[0] < 10);
}
