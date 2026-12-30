//! Unit tests for `VirtualJoystick` and `ActionButtonCluster`.

use super::*;

#[test]
fn joystick_deadzone_remaps_and_clamps_to_unit_disk() {
    let mut joy = VirtualJoystick::new([50.0, 50.0], 40.0, 0.25, false, [0.0, 0.0, 120.0, 120.0]);
    joy.handle_touch(1, TouchPhase::Down, 55.0, 50.0);
    assert_eq!(joy.axis(), [0.0, 0.0]); // inside deadzone (5/40 = 0.125)

    joy.handle_touch(1, TouchPhase::Move, 90.0, 50.0);
    let [ax, ay] = joy.axis();
    assert!((ax - 1.0).abs() < 1e-4 && ay.abs() < 1e-4);
    assert!((joy.magnitude() - 1.0).abs() < 1e-4);

    // Overshoot beyond max_radius stays clamped to 1.0.
    joy.handle_touch(1, TouchPhase::Move, 250.0, 50.0);
    assert!((joy.magnitude() - 1.0).abs() < 1e-4);

    // Non-owning pointer release does not reset.
    joy.handle_touch(99, TouchPhase::Up, 250.0, 50.0);
    assert_eq!(joy.active_pointer, Some(1));

    joy.handle_touch(1, TouchPhase::Up, 250.0, 50.0);
    assert_eq!(joy.axis(), [0.0, 0.0]);
}

#[test]
fn floating_joystick_snaps_anchor_and_ignores_outside_zone() {
    let mut joy = VirtualJoystick::new([0.0, 0.0], 50.0, 0.1, true, [0.0, 0.0, 100.0, 100.0]);
    joy.handle_touch(1, TouchPhase::Down, 150.0, 50.0);
    assert_eq!(joy.active_pointer, None);

    joy.handle_touch(2, TouchPhase::Down, 40.0, 60.0);
    assert_eq!(joy.anchor, [40.0, 60.0]);
    joy.handle_touch(2, TouchPhase::Move, 40.0, 110.0);
    assert!((joy.axis()[1] - 1.0).abs() < 1e-4);
}

#[test]
fn action_button_cluster_tracks_down_and_just_pressed() {
    let mut cluster = ActionButtonCluster::new([
        ActionButtonZone::new([200.0, 200.0], 30.0),
        ActionButtonZone::new([260.0, 180.0], 30.0),
        ActionButtonZone::default(),
        ActionButtonZone::default(),
    ]);
    cluster.begin_tick();
    cluster.handle_touch(7, TouchPhase::Down, 205.0, 200.0);
    assert!(cluster.is_down(0));
    assert!(cluster.is_just_pressed(0));
    assert!(!cluster.is_down(1));

    cluster.begin_tick();
    assert!(cluster.is_down(0));
    assert!(!cluster.is_just_pressed(0));

    cluster.handle_touch(7, TouchPhase::Up, 205.0, 200.0);
    assert!(!cluster.is_down(0));
    assert!(!cluster.is_just_pressed(0));
}
