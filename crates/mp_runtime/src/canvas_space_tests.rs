use super::CanvasSpace;

#[test]
fn round_trip_y_down_and_y_up() {
    let down = CanvasSpace::default_canvas(800.0, 600.0);
    let c = down.world_to_canvas([12.5, -30.0]);
    assert_eq!(c, [412.5, 270.0]);
    assert_eq!(down.canvas_to_world(c), [12.5, -30.0]);

    let up = CanvasSpace {
        origin: [400.0, 300.0],
        pixels_per_unit: 20.0,
        y_up: true,
    };
    let cu = up.world_to_canvas([2.0, 3.0]);
    assert_eq!(cu, [440.0, 240.0]);
    let wu = up.canvas_to_world(cu);
    assert!((wu[0] - 2.0).abs() < 1e-5);
    assert!((wu[1] - 3.0).abs() < 1e-5);
    assert_eq!(up.size_to_canvas([4.0, 2.0]), [80.0, 40.0]);
    assert_eq!(up.size_to_world([80.0, 40.0]), [4.0, 2.0]);
}

#[test]
fn non_finite_and_zero_scale_are_guarded() {
    let bad = CanvasSpace {
        origin: [f32::NAN, 100.0],
        pixels_per_unit: 0.0,
        y_up: false,
    };
    assert_eq!(bad.world_to_canvas([5.0, f32::INFINITY]), [5.0, 100.0]);
    assert_eq!(bad.canvas_to_world([5.0, 100.0]), [5.0, 0.0]);
}
