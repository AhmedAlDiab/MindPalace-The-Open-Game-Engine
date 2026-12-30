//! M12.4: one particle pool on `FxState` plus portable trig.

use mp_runtime::GameApp;
use mp_runtime::particles::{EmitterSpec, ParticlePool};

/// A scene with no drawables and, critically, no `ParticleEmitter` components.
fn bare_app() -> GameApp {
    let scene = serde_json::from_str(
        r#"{"version":1,"name":"m124","canvas":{"width":200,"height":200},"root_entities":[]}"#,
    )
    .expect("scene parses");
    GameApp::from_scene(scene, 42).expect("scene builds")
}

fn burst() -> EmitterSpec {
    EmitterSpec {
        lifetime: 1.0,
        speed: [10.0, 20.0],
        gravity: [0.0, 0.0],
        start_size: 8.0,
        end_size: 0.0,
        start_color: [1.0, 1.0, 1.0, 1.0],
        end_color: [1.0, 1.0, 1.0, 0.0],
        rate: 0.0,
        uv_rect: None,
        texture_slot: None,
    }
}

#[test]
fn manual_emit_renders_without_ecs_emitters() {
    let mut app = bare_app();
    assert_eq!(app.quads().len(), 0, "a bare scene draws nothing");
    assert_eq!(app.particles_mut().emit(&burst(), [10.0, 20.0], 3), 3);
    assert_eq!(app.particles().alive(), 3);
    assert_eq!(
        app.quads().len(),
        3,
        "the shared pool must render with zero ECS emitters"
    );
    // The pool is advanced by `FxState`, not by a second copy on `GameApp`.
    app.step();
    assert_eq!(app.particles().alive(), 3, "one tick must not expire them");
    assert_eq!(app.quads().len(), 3);
}

#[test]
fn reload_scene_clears_the_particle_pool() {
    let mut app = bare_app();
    app.particles_mut().emit(&burst(), [10.0, 20.0], 4);
    assert_eq!(app.particles().alive(), 4);
    app.reload_scene(app.scene().clone())
        .expect("reload succeeds");
    assert_eq!(app.particles().alive(), 0, "a rebuild starts empty");
    assert_eq!(app.quads().len(), 0);
}

#[test]
fn non_finite_rate_does_not_poison_the_pool() {
    let mut app = bare_app();
    let mut spec = burst();
    spec.rate = f32::INFINITY;
    app.particles_mut()
        .emit_timed(&spec, [0.0, 0.0], f32::INFINITY);
    spec.rate = f32::NAN;
    app.particles_mut().emit_timed(&spec, [0.0, 0.0], f32::NAN);
    assert_eq!(app.particles().alive(), 0);

    // `carry` was never poisoned, so ordinary timed emission still works.
    spec.rate = 10.0;
    app.particles_mut().emit_timed(&spec, [0.0, 0.0], 0.1);
    assert_eq!(app.particles().alive(), 1);
}

#[test]
fn pool_clear_resets_live_count_and_carry() {
    let mut pool = ParticlePool::new(9);
    let mut spec = burst();
    spec.rate = 10.0;
    assert_eq!(pool.emit(&spec, [0.0, 0.0], 5), 5);
    pool.emit_timed(&spec, [0.0, 0.0], 0.05); // half a particle of carry
    pool.clear();
    assert_eq!(pool.alive(), 0);
    assert_eq!(pool.emit(&spec, [0.0, 0.0], 2), 2);
    assert_eq!(pool.alive(), 2);
    // A cleared carry starts from zero: half a rate-step emits nothing.
    pool.emit_timed(&spec, [0.0, 0.0], 0.05);
    assert_eq!(pool.alive(), 2);
}

#[test]
fn alive_count_tracks_expiry_exactly() {
    let mut pool = ParticlePool::new(5);
    let mut spec = burst();
    spec.lifetime = 0.5;
    assert_eq!(pool.emit(&spec, [0.0, 0.0], 5), 5);
    pool.update(0.25);
    assert_eq!(pool.alive(), 5);
    pool.update(0.3);
    assert_eq!(pool.alive(), 0);
}

#[test]
fn sin_cos_rad_matches_scalar_trig_within_tolerance() {
    let mut worst = 0.0f32;
    for angle in [
        0.0,
        0.5,
        1.0,
        2.5,
        -3.0,
        core::f32::consts::TAU,
        core::f32::consts::PI,
    ] {
        let (sin, cos) = mp_core::sin_cos_rad(angle);
        worst = worst.max((sin - angle.sin()).abs());
        worst = worst.max((cos - angle.cos()).abs());
        assert!(
            (sin - angle.sin()).abs() < 1e-6 && (cos - angle.cos()).abs() < 1e-6,
            "angle {angle}: got ({sin}, {cos}), expected ({}, {})",
            angle.sin(),
            angle.cos()
        );
    }
    assert!(worst < 1e-6, "worst deviation was {worst}");
}
