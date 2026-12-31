use super::*;

#[test]
fn pixel_perfect_snaps_camera_position_to_integer_pixels() {
    let mut cam = Camera2D::centered_on(320, 240);
    cam.x = 100.4;
    cam.y = 50.6;
    cam.pixel_perfect = true;
    let rig = CameraRig::new(&cam, 1);
    assert!(rig.pixel_perfect());
    let view = rig.view([320.0, 240.0]);
    assert_eq!(view.x, 100.0);
    assert_eq!(view.y, 51.0);
    let unshaken = rig.unshaken_view([320.0, 240.0]);
    assert_eq!(unshaken.x, 100.0);
    assert_eq!(unshaken.y, 51.0);
}

#[test]
fn camera_bounds_helpers_match_view_rectangle_semantics() {
    let world = CameraBounds::from_world_size(1280.0, 720.0);
    assert_eq!(world.min_x, 0.0);
    assert_eq!(world.min_y, 0.0);
    assert_eq!(world.max_x, 1280.0);
    assert_eq!(world.max_y, 720.0);

    let center = CameraBounds::from_center_range(100.0, 50.0, 500.0, 350.0, 200.0, 100.0);
    assert_eq!(center.min_x, 0.0);
    assert_eq!(center.max_x, 600.0);
    assert_eq!(center.min_y, 0.0);
    assert_eq!(center.max_y, 400.0);
}
