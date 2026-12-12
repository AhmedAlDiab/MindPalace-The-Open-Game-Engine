use mp_core::Color;
use mp_render_2d::HeadlessRenderer;
use mp_runtime::GameApp;

#[test]
fn mid_grey_clear_matches_authored_shape_fill() {
    let scene = serde_json::from_str(r#"{"version":1,"name":"grey","canvas":{"width":32,"height":32,"background":[0.5,0.5,0.5,1]},"root_entities":[{"id":1,"components":{"Transform":{"x":16,"y":16},"ShapeSdf":{"shape":"circle","size":[16,16],"fill":[0.5,0.5,0.5,1]}}}]}"#).unwrap();
    let app = GameApp::from_scene(scene, 1).unwrap();
    let clear = Color::new(0.5, 0.5, 0.5, 1.0);
    assert_eq!(app.clear_color(), clear);
    let quads = app.quads();
    let mut renderer = HeadlessRenderer::new(32, 32).unwrap();
    // A contrasting clear proves that the centre sample really hits the shape.
    for background in [Color::BLACK, clear] {
        renderer.render(background, &quads, (32, 32), app.camera_view(), None);
        let rgba = renderer.read_rgba().unwrap();
        let centre = (16 * 32 + 16) * 4;
        for channel in 0..3 {
            assert!(rgba[centre + channel].abs_diff(128) <= 1);
            if background == clear {
                assert!(rgba[channel].abs_diff(rgba[centre + channel]) <= 1);
            } else {
                assert_eq!(rgba[channel], 0);
            }
        }
    }
}
