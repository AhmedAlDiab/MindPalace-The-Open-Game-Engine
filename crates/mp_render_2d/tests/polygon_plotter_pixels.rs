//! Headless GPU pixel verification for 2D polygons, ribbons, arrows, arcs, and plotters.

use mp_core::Color;
use mp_render_2d::{
    ArrowStyle, CameraView, HeadlessRenderer, PlotStyle, PolygonBatch, PolygonPipeline,
    RibbonStyle, plot_radar, plot_sparkline, plot_waveform, push_dashed_arc, push_telegraph_arrow,
    push_trail,
};

fn render_batch(batch: &PolygonBatch) -> Vec<u8> {
    let mut headless = HeadlessRenderer::new(160, 120).expect("headless renderer");
    let mut poly_pipe =
        PolygonPipeline::new(&headless.gpu().device, wgpu::TextureFormat::Rgba8UnormSrgb)
            .expect("polygon pipeline");
    let cam = CameraView {
        x: 80.0,
        y: 60.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    headless.render_with(
        Color::new(0.0, 0.0, 0.0, 1.0),
        |gpu, encoder, view, _, _| {
            poly_pipe.render(
                &gpu.device,
                &gpu.queue,
                encoder,
                view,
                (160, 120),
                cam,
                None,
                batch,
            );
        },
    );
    headless.read_rgba().expect("read_rgba")
}

fn px(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * 160 + x) * 4;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

#[test]
fn concave_polygon_trail_arrow_arc_and_plotters_render_expected_pixels() {
    let mut batch = PolygonBatch::with_capacity(512, 1024);
    // Concave L-shape covering [10..50, 10..50] with notch [30..50, 30..50].
    batch.push_polygon(
        &[
            [10.0, 10.0],
            [50.0, 10.0],
            [50.0, 30.0],
            [30.0, 30.0],
            [30.0, 50.0],
            [10.0, 50.0],
        ],
        [1.0, 0.0, 0.0, 1.0],
    );
    let pixels = render_batch(&batch);
    assert!(px(&pixels, 20, 20)[0] > 200, "interior must be red");
    assert!(
        px(&pixels, 42, 42)[0] < 20,
        "concave notch must remain black"
    );

    // Combined ribbon, arrow, dashed arc, sparkline, waveform, and radar.
    batch.clear();
    push_trail(
        &mut batch,
        &[[10.0, 20.0], [40.0, 20.0], [70.0, 30.0]],
        8.0,
        2.0,
        [0.0, 1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0, 1.0],
    );
    push_telegraph_arrow(
        &mut batch,
        [10.0, 60.0],
        [60.0, 60.0],
        ArrowStyle {
            width: 4.0,
            head_length: 12.0,
            head_width: 14.0,
            color: [1.0, 1.0, 0.0, 1.0],
        },
    );
    push_dashed_arc(
        &mut batch,
        [120.0, 35.0],
        20.0,
        0.0,
        core::f32::consts::PI,
        4,
        4.0,
        [1.0, 0.5, 0.0, 1.0],
    );
    let style = PlotStyle::default();
    plot_sparkline(
        &mut batch,
        [10.0, 80.0, 45.0, 30.0],
        &[0.1, 0.8, 0.3, 0.9, 0.5],
        style,
    );
    plot_waveform(
        &mut batch,
        [62.0, 80.0, 40.0, 30.0],
        &[0.2, 0.9, 0.4, 0.8],
        style,
    );
    plot_radar(
        &mut batch,
        [130.0, 90.0],
        20.0,
        &[0.8, 0.6, 0.9, 0.5, 0.7],
        style,
    );
    // Guard check: degenerate inputs emit nothing without panicking.
    mp_render_2d::push_polyline(
        &mut batch,
        &[[0.0, 0.0]],
        RibbonStyle {
            width: 2.0,
            color: [1.0; 4],
        },
    );
    batch.push_polygon(&[[f32::NAN, 0.0], [1.0, 0.0], [0.0, 1.0]], [1.0; 4]);

    let combo = render_batch(&batch);
    let lit = combo
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 20 || p[1] > 20 || p[2] > 20)
        .count();
    assert!(
        lit > 500,
        "expected plotted primitives to light >500 pixels, got {lit}"
    );
}

#[test]
fn polygon_pipeline_overflow_mid_frame_preserves_prior_pass() {
    let mut headless = HeadlessRenderer::new(160, 120).expect("headless");
    let mut poly =
        PolygonPipeline::new(&headless.gpu().device, wgpu::TextureFormat::Rgba8UnormSrgb)
            .expect("pipe");
    let cam = CameraView {
        x: 80.0,
        y: 60.0,
        zoom: 1.0,
        rotation_rad: 0.0,
    };
    let mut first = PolygonBatch::with_capacity(512, 512);
    first.push_convex_fan(
        &[[10.0, 10.0], [50.0, 10.0], [50.0, 50.0], [10.0, 50.0]],
        [1.0, 0.0, 0.0, 1.0],
    );
    for _ in 0..59 {
        first.push_convex_fan(
            &[[0.0, 0.0], [0.1, 0.0], [0.1, 0.1], [0.0, 0.1]],
            [1.0, 0.0, 0.0, 1.0],
        );
    }
    let mut second = PolygonBatch::with_capacity(512, 512);
    second.push_convex_fan(
        &[[90.0, 10.0], [130.0, 10.0], [130.0, 50.0], [90.0, 50.0]],
        [0.0, 0.0, 1.0, 1.0],
    );
    for _ in 0..29 {
        second.push_convex_fan(
            &[[0.0, 0.0], [0.1, 0.0], [0.1, 0.1], [0.0, 0.1]],
            [0.0, 0.0, 1.0, 1.0],
        );
    }
    headless.render_with(
        Color::new(0.0, 0.0, 0.0, 1.0),
        |gpu, encoder, view, _, _| {
            poly.begin_frame();
            poly.render(
                &gpu.device,
                &gpu.queue,
                encoder,
                view,
                (160, 120),
                cam,
                None,
                &first,
            );
            poly.render(
                &gpu.device,
                &gpu.queue,
                encoder,
                view,
                (160, 120),
                cam,
                None,
                &second,
            );
        },
    );
    let pixels = headless.read_rgba().expect("read");
    let red = px(&pixels, 20, 20);
    let blue = px(&pixels, 100, 20);
    assert!(
        red[0] > 200 && red[1] < 30 && red[2] < 30,
        "first pass must stay red after overflow: {red:?}"
    );
    assert!(
        blue[0] < 30 && blue[1] < 30 && blue[2] > 200,
        "second pass must be blue after overflow: {blue:?}"
    );
}
