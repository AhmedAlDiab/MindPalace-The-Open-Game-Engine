use mp_runtime::prelude::*;
use mp_schema::Camera2D;

#[test]
fn aspect_padding_world_and_zoom_constraints() {
    let mut rig = CameraRig::new(
        &Camera2D {
            x: 0.,
            y: 0.,
            zoom: 1.,
            pixel_perfect: false,
        },
        42,
    );
    assert!(rig.snap_to_bounds([0., 0.], [100., 50.], [10., 5.], [240., 120.]));
    let view = rig.view([240., 120.]);
    assert_eq!([view.x, view.y, view.zoom], [50., 25., 2.]);
    assert!(rig.set_zoom_limits(1., 4.));
    assert!(!rig.fit_bounds([0., 0.], [1000., 1000.], [0.; 2], [240., 120.]));
    assert_eq!(rig.view([240., 120.]), view);
    rig.set_bounds(Some(CameraBounds {
        min_x: 0.,
        max_x: 200.,
        min_y: 0.,
        max_y: 100.,
    }));
    assert!(rig.snap_to_bounds([0., 0.], [20., 20.], [0.; 2], [240., 120.]));
    let view = rig.view([240., 120.]);
    assert_eq!([view.x, view.y, view.zoom], [30., 15., 4.]);
    assert!(!rig.snap_to_bounds([-1., 0.], [20., 20.], [0.; 2], [240., 120.]));
    assert!(!rig.set_zoom_limits(f32::NAN, 3.));
}

#[test]
fn fit_smooths_and_explicit_control_cancels() {
    let scene = serde_json::from_str(
        r#"{"name":"fit","canvas":{"width":200,"height":100},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let rig = app.camera_rig_mut();
    rig.set_smoothing(0.5);
    assert!(rig.fit_bounds([0., 0.], [100., 50.], [0.; 2], [200., 100.]));
    app.step();
    assert_eq!(app.camera_view().zoom, 1.5);
    app.camera_rig_mut().set_zoom(3.);
    app.step();
    assert_eq!(app.camera_view().zoom, 3.);
}
