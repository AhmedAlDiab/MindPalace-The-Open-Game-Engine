use mp_render_2d::{CameraView, HeadlessRenderer, QUAD_SDF_SHAPE_HEXAGON, QuadInstance};

#[test]
fn hexagon_renders_filled_center_crisp_border_and_transparent_corners() {
    let width = 160u32;
    let height = 160u32;
    let mut renderer = HeadlessRenderer::new(width, height).expect("headless renderer");
    let mut quad = QuadInstance::sdf(
        [80.0, 80.0],
        [50.0, 50.0],
        0.0,
        0.0,
        [1.0, 0.0, 0.0, 1.0],
        [0.0, 1.0, 0.0, 1.0],
        4.0,
    );
    quad.set_sdf_shape(QUAD_SDF_SHAPE_HEXAGON);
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

    // Center pixel is red fill.
    let center = pixel(80, 80);
    assert!(center[0] > 200 && center[1] < 20, "center={center:?}");
    // Top border edge (~50 px above center at y=31) is green border.
    let border = pixel(80, 32);
    assert!(border[1] > 150, "border={border:?}");
    // Outer corners inside the 100x100 quad (e.g. 34, 34) lie outside the hexagon.
    let corner = pixel(34, 34);
    assert!(corner[0] < 10 && corner[1] < 10, "corner={corner:?}");
}
