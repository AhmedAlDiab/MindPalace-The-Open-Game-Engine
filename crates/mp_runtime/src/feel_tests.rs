//! Unit tests for the game-feel and accessibility kit.

use super::*;
use crate::GameApp;

#[test]
fn squash_spring_preserves_volume_and_respects_reduced_motion() {
    let mut spring = SquashSpring::default();
    let full = GameFeelConfig::default();
    spring.trigger(6.0);
    let [sx, sy] = spring.step(1.0 / 60.0, &full);
    assert!(sx > 1.0);
    assert!((sx * sy - 1.0).abs() < 1e-4);

    let mut reduced = SquashSpring::default();
    let calm = GameFeelConfig {
        reduced_motion: 1.0,
        ..Default::default()
    };
    reduced.trigger(6.0);
    assert_eq!(reduced.step(1.0 / 60.0, &calm), [1.0, 1.0]);
}

#[test]
fn squash_spring_guards_non_finite_inputs() {
    let mut spring = SquashSpring::default();
    spring.trigger(f32::NAN);
    spring.trigger(f32::INFINITY);
    let out = spring.step(
        f32::NAN,
        &GameFeelConfig {
            reduced_motion: f32::NAN,
            flash_intensity: f32::INFINITY,
            max_hitstop_ticks: 12,
        },
    );
    assert_eq!(out, [1.0, 1.0]);
}

#[test]
fn hit_flash_counts_down_and_scales_by_flash_intensity() {
    let mut flash = HitFlash::default();
    let full = GameFeelConfig::default();
    assert_eq!(flash.active_flash(&full), [0.0; 4]);

    flash.trigger(4, [1.0, 0.2, 0.1, 1.0]);
    let f0 = flash.active_flash(&full);
    assert_eq!(f0, [1.0, 0.2, 0.1, 1.0]);

    let half = GameFeelConfig {
        flash_intensity: 0.5,
        ..Default::default()
    };
    assert!((flash.active_flash(&half)[3] - 0.5).abs() < 1e-5);

    for _ in 0..4 {
        flash.tick();
    }
    assert_eq!(flash.active_flash(&full), [0.0; 4]);
}

#[test]
fn knockback_decays_to_zero_and_scales_with_reduced_motion() {
    let mut kb = Knockback::default();
    kb.apply(100.0, -50.0, &GameFeelConfig::default());
    assert_eq!(kb.velocity, [100.0, -50.0]);
    for _ in 0..200 {
        kb.step(1.0 / 60.0, 10.0);
    }
    assert_eq!(kb.velocity, [0.0, 0.0]);

    kb.apply(
        100.0,
        -50.0,
        &GameFeelConfig {
            reduced_motion: 1.0,
            ..Default::default()
        },
    );
    assert_eq!(kb.velocity, [0.0, 0.0]);
}

#[test]
fn game_app_request_hitstop_max_does_not_stack() {
    let scene = serde_json::from_str(
        r#"{"version":1,"name":"feel","canvas":{"width":320,"height":480,"background":[0,0,0,1]},"root_entities":[]}"#,
    )
    .expect("valid scene");
    let mut app = GameApp::from_scene(scene, 7).expect("app");
    app.request_hitstop_max(4);
    app.request_hitstop_max(4);
    assert_eq!(app.time_control.hitstop_remaining(), 4);

    app.request_hitstop_max(3);
    assert_eq!(app.time_control.hitstop_remaining(), 4);

    app.request_hitstop_max(6);
    assert_eq!(app.time_control.hitstop_remaining(), 6);
}
