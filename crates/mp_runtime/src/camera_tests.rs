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
