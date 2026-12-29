use super::*;
use crate::camera_rig::Camera3DRig;
use core::f32::consts::{FRAC_PI_2, TAU};
use mp_core::Aabb3;

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

#[test]
fn yaw_wraps_and_pitch_clamps_safely() {
    let mut arm = SpringArm3D {
        min_pitch: -10.0,
        max_pitch: 10.0,
        ..SpringArm3D::default()
    };
    arm.yaw = 0.25;
    arm.pitch = 0.0;
    arm.apply_look_delta(-1.0, 5.0, 1.0);
    assert!((arm.yaw - (TAU - 0.75)).abs() < 1e-5, "yaw={}", arm.yaw);
    assert!(arm.pitch < FRAC_PI_2 && arm.pitch > 0.0);
    assert!((arm.pitch - MAX_ABS_PITCH).abs() < 1e-6);

    arm.apply_look_delta(TAU + 0.5, -10.0, 1.0);
    assert!((arm.yaw - (TAU - 0.25)).abs() < 1e-5, "yaw={}", arm.yaw);
    assert!((arm.pitch + MAX_ABS_PITCH).abs() < 1e-6);
}

#[test]
fn non_finite_look_deltas_and_sensitivity_are_ignored() {
    let mut arm = SpringArm3D {
        yaw: 0.7,
        pitch: -0.2,
        ..SpringArm3D::default()
    };
    for (dx, dy, sens) in [
        (f32::NAN, 0.1, 0.01),
        (0.1, f32::INFINITY, 0.01),
        (0.1, 0.1, f32::NEG_INFINITY),
        (f32::INFINITY, f32::NAN, f32::NAN),
    ] {
        arm.apply_look_delta(dx, dy, sens);
        assert_eq!(arm.yaw, 0.7);
        assert_eq!(arm.pitch, -0.2);
    }
}

#[test]
fn basis_and_shoulder_offset_are_orthonormal() {
    let arm = SpringArm3D {
        yaw: 0.85,
        pitch: -0.35,
        arm_length: 5.0,
        shoulder_offset: [1.2, 1.6, 0.0],
        ..SpringArm3D::default()
    };
    let (right, up, forward) = arm.basis();
    for v in [right, up, forward] {
        assert!((dot(v, v) - 1.0).abs() < 1e-5, "{v:?}");
    }
    assert!(dot(right, up).abs() < 1e-5);
    assert!(dot(right, forward).abs() < 1e-5);
    assert!(dot(up, forward).abs() < 1e-5);

    let pivot = [2.0, 0.0, -3.0];
    let (eye, target) = arm.resolve_eye(pivot, &[]);
    let offset_vec = sub(target, pivot);
    let arm_vec = sub(eye, target);
    assert!(
        dot(offset_vec, arm_vec).abs() < 1e-4,
        "shoulder offset without forward must stay orthogonal to arm ray"
    );
    assert!((dist(eye, target) - 5.0).abs() < 1e-4);
}

#[test]
fn unobstructed_arm_uses_full_length_and_populates_camera() {
    let arm = SpringArm3D {
        yaw: 0.0,
        pitch: 0.0,
        arm_length: 6.0,
        shoulder_offset: [0.0, 1.5, 0.0],
        ..SpringArm3D::default()
    };
    let mut cam = Camera3D::default();
    arm.apply_to_camera([0.0, 0.0, 0.0], &[], &mut cam);
    assert!((cam.target[1] - 1.5).abs() < 1e-5);
    assert!((cam.eye[2] - 6.0).abs() < 1e-5);
    let view = cam.view_matrix();
    assert!(view.iter().flatten().all(|v| v.is_finite()));
}

#[test]
fn occluders_shorten_arm_with_margin_and_min_clamp() {
    let arm = SpringArm3D {
        yaw: 0.0,
        pitch: 0.0,
        arm_length: 10.0,
        min_arm_length: 1.0,
        shoulder_offset: [0.0, 0.0, 0.0],
        collision_margin: 0.5,
        ..SpringArm3D::default()
    };
    let far_wall = Aabb3::new([-2.0, -2.0, 6.0], [2.0, 2.0, 8.0]);
    let near_wall = Aabb3::new([-2.0, -2.0, 4.0], [2.0, 2.0, 5.0]);
    let (eye, target) = arm.resolve_eye([0.0; 3], &[far_wall, near_wall]);
    assert!((dist(eye, target) - 3.5).abs() < 1e-4, "eye={eye:?}");

    let enclosing = Aabb3::new([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
    let (eye_min, target_min) = arm.resolve_eye([0.0; 3], &[enclosing]);
    assert!(
        (dist(eye_min, target_min) - 1.0).abs() < 1e-4,
        "min clamp failed: {eye_min:?}"
    );
}

#[test]
fn deterministic_parity_and_camera_rig_composition() {
    let run = || {
        let mut arm = SpringArm3D::new(7.0);
        let mut rig = Camera3DRig::new([0.0; 3], [0.0, 2.0, 6.0]);
        rig.set_zoom(0.5);
        rig.add_trauma(0.6);
        let wall = Aabb3::new([-3.0, -3.0, 10.0], [3.0, 3.0, 12.0]);
        let mut cam = Camera3D::default();
        for _ in 0..10 {
            arm.apply_look_delta(12.0, -3.0, 0.01);
            rig.step([4.0, 1.0, -2.0], 1.0 / 60.0);
            rig.apply_spring_arm(&arm, &[wall], &mut cam);
        }
        (cam.eye, cam.target, cam.up)
    };
    let (eye_a, target_a, up_a) = run();
    let (eye_b, target_b, up_b) = run();
    for i in 0..3 {
        assert_eq!(eye_a[i].to_bits(), eye_b[i].to_bits());
        assert_eq!(target_a[i].to_bits(), target_b[i].to_bits());
        assert_eq!(up_a[i].to_bits(), up_b[i].to_bits());
    }
}
