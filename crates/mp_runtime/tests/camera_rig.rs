use mp_runtime::prelude::*;

fn scene() -> mp_schema::Scene {
    serde_json::from_str(r#"{"name":"camera","canvas":{"width":128,"height":256},"root_entities":[{"id":1,"components":{"Transform":{"x":100,"y":200}}},{"id":2,"components":{"Camera2D":{"x":64,"y":128,"zoom":1}}}]}"#).unwrap()
}

#[test]
fn follow_deadzone_missing_target_and_zoom_sanitization() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    let rig = app.camera_rig_mut();
    rig.set_follow(Some(CameraFollow::Entity(StableId(1))));
    rig.set_smoothing(0.5);
    rig.set_deadzone(Some([4., 8.]));
    app.step();
    assert_eq!((app.camera_view().x, app.camera_view().y), (80., 160.));
    app.despawn(StableId(1));
    app.step();
    assert_eq!((app.camera_view().x, app.camera_view().y), (80., 160.));
    app.camera_rig_mut().set_zoom(-3.);
    assert_eq!(app.camera_view().zoom, 0.01);
    app.camera_rig_mut().set_zoom(f32::NAN);
    assert_eq!(app.camera_view().zoom, 0.01);
}

#[test]
fn shake_replays_without_gameplay_rng_and_projection_roundtrips() {
    let mut a = GameApp::from_scene(scene(), 42).unwrap();
    let mut b = GameApp::from_scene(scene(), 42).unwrap();
    for app in [&mut a, &mut b] {
        app.camera_rig_mut().add_trauma(1.);
    }
    for _ in 0..90 {
        a.rng_mut().next_u64();
        a.step();
        b.step();
        assert_eq!(a.camera_view(), b.camera_view());
        let rig = a.camera_rig();
        let point = [13., 221.];
        let world = rig.screen_to_world(point, [128., 256.]);
        let back = rig.world_to_screen(world, [128., 256.]);
        assert!((back[0] - point[0]).abs() < 0.0001 && (back[1] - point[1]).abs() < 0.0001);
    }
    assert_eq!(a.camera_rig().trauma(), 0.);
    assert_eq!(a.camera_view().rotation_rad, 0.);
}

#[test]
fn unshaken_projection_stays_stable_during_active_trauma() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    let screen = [13., 221.];
    let before = app
        .camera_rig()
        .screen_to_world_unshaken(screen, [128., 256.]);
    app.camera_rig_mut().add_trauma(1.);
    app.step();
    let after = app
        .camera_rig()
        .screen_to_world_unshaken(screen, [128., 256.]);
    assert_eq!(before, after);
    assert_ne!(
        app.camera_rig().screen_to_world(screen, [128., 256.]),
        after,
        "the shaken projection should remain distinct while trauma is active"
    );
    let back = app
        .camera_rig()
        .world_to_screen_unshaken(after, [128., 256.]);
    assert!((back[0] - screen[0]).abs() < 0.001 && (back[1] - screen[1]).abs() < 0.001);
    let view = app.camera_rig().unshaken_view([128., 256.]);
    assert_eq!(view.rotation_rad, 0.);
}

#[test]
fn bounds_contain_rotated_shaken_corners_and_small_world_centers() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    app.camera_rig_mut().set_bounds(Some(CameraBounds {
        min_x: 0.,
        max_x: 512.,
        min_y: 0.,
        max_y: 512.,
    }));
    app.camera_rig_mut().set_position([0., 512.]);
    app.camera_rig_mut().add_trauma(1.);
    app.step();
    for p in [[0., 0.], [128., 0.], [0., 256.], [128., 256.]] {
        let w = app.camera_rig().screen_to_world(p, [128., 256.]);
        assert!(w.iter().all(|v| *v >= -0.001 && *v <= 512.001), "{w:?}");
    }
    app.camera_rig_mut().set_bounds(Some(CameraBounds {
        min_x: 10.,
        max_x: 30.,
        min_y: 20.,
        max_y: 60.,
    }));
    assert_eq!((app.camera_view().x, app.camera_view().y), (20., 40.));
}

struct Plugin;
impl GamePlugin for Plugin {
    fn register(&self, app: &mut GameApp) {
        app.camera_rig_mut().set_position([7., 9.]);
        app.camera_rig_mut().set_zoom(2.);
        app.camera_rig_mut()
            .set_follow(Some(CameraFollow::Point([100., 200.])));
        app.camera_rig_mut().set_smoothing(0.5);
        app.camera_rig_mut().set_deadzone(Some([4., 8.]));
        app.camera_rig_mut().set_shake_config(CameraShakeConfig {
            max_offset_px: [3., 5.],
            max_rotation_rad: 0.02,
            decay_per_sec: 0.,
        });
        app.camera_rig_mut().add_trauma(1.);
    }
}

#[test]
fn plugin_initial_state_survives_build_reload_preserves_config_and_reseeds() {
    let mut app = GameApp::from_scene_with_plugin(scene(), 42, &Plugin).unwrap();
    assert_eq!(
        (
            app.camera_view().x,
            app.camera_view().y,
            app.camera_view().zoom
        ),
        (7., 9., 2.)
    );
    assert_eq!(app.camera_rig().trauma(), 1.);
    app.run_ticks(7);
    app.reload_scene(scene()).unwrap();
    assert_eq!(app.camera_rig().trauma(), 0.);
    assert_eq!(
        (
            app.camera_view().x,
            app.camera_view().y,
            app.camera_view().zoom
        ),
        (64., 128., 1.)
    );
    app.step();
    assert_eq!((app.camera_view().x, app.camera_view().y), (80., 160.));
    app.reload_scene(scene()).unwrap();
    app.camera_rig_mut().add_trauma(1.);
    app.step();
    let first = app.camera_view();
    app.reload_scene(scene()).unwrap();
    app.camera_rig_mut().add_trauma(1.);
    app.step();
    assert_eq!(app.camera_view(), first);
}

#[test]
fn set_smoothing_zero_snaps_immediately() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    app.camera_rig_mut().set_position([0.0, 0.0]);
    app.camera_rig_mut()
        .set_follow(Some(CameraFollow::Point([320.0, 240.0])));
    app.camera_rig_mut().set_smoothing(0.0);
    app.step();
    assert_eq!((app.camera_view().x, app.camera_view().y), (320.0, 240.0));
}
