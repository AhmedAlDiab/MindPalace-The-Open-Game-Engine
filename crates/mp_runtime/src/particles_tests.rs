//! Unit tests for the fixed-capacity particle pool (including textured atlas particles).

use super::*;

fn spec() -> EmitterSpec {
    EmitterSpec {
        lifetime: 0.5,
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
fn burst_emits_and_expires() {
    let mut pool = ParticlePool::new(7);
    assert_eq!(pool.emit(&spec(), [0.0, 0.0], 10), 10);
    assert_eq!(pool.alive(), 10);
    pool.update(0.6);
    assert_eq!(pool.alive(), 0);
}

#[test]
fn capacity_is_enforced() {
    let mut pool = ParticlePool::new(7);
    assert_eq!(pool.emit(&spec(), [0.0, 0.0], u16::MAX), MAX_PARTICLES);
    assert_eq!(pool.emit(&spec(), [0.0, 0.0], 1), 0);
}

#[test]
fn quads_match_live_particles() {
    let mut pool = ParticlePool::new(7);
    pool.emit(&spec(), [10.0, 10.0], 5);
    let mut batch = QuadBatch::with_capacity(16);
    batch.clear();
    pool.quads_into(&mut batch);
    assert_eq!(batch.instances().len(), 5);
}

#[test]
fn same_seed_gives_the_same_positions() {
    let mut first = ParticlePool::new(11);
    let mut second = ParticlePool::new(11);
    first.emit(&spec(), [0.0, 0.0], 4);
    second.emit(&spec(), [0.0, 0.0], 4);
    first.update(0.25);
    second.update(0.25);
    for index in 0..4 {
        assert_eq!(
            first.particles[index].position,
            second.particles[index].position
        );
    }
}

#[test]
fn timed_emission_carries_the_remainder() {
    let mut pool = ParticlePool::new(3);
    let mut timed = spec();
    timed.rate = 10.0;
    pool.emit_timed(&timed, [0.0, 0.0], 0.05);
    assert_eq!(pool.alive(), 0);
    pool.emit_timed(&timed, [0.0, 0.0], 0.05);
    assert_eq!(pool.alive(), 1);
}

#[test]
fn aabb_emission_samples_reproducibly_and_preserves_layer() {
    let area = Aabb2d {
        min: [10.0, 20.0],
        max: [110.0, 220.0],
    };
    let mut first = ParticlePool::new(42);
    let mut second = ParticlePool::new(42);
    assert_eq!(first.emit_in_aabb(&spec(), &area, 32), 32);
    assert_eq!(second.emit_in_aabb(&spec(), &area, 32), 32);
    for (a, b) in first.particles.iter().zip(second.particles.iter()).take(32) {
        assert_eq!(a.position, b.position);
        assert!((10.0..=110.0).contains(&a.position[0]));
        assert!((20.0..=220.0).contains(&a.position[1]));
    }
    assert!(
        first
            .particles
            .iter()
            .take(32)
            .any(|p| p.position != area.center())
    );
    let mut quads = Vec::with_capacity(32);
    first.emit_into_layer(&mut quads, 7.0);
    assert_eq!(quads.len(), 32);
    assert!(quads.iter().all(|q| q.params[2] == 7.0));
}

#[test]
fn textured_particles_emit_sprite_quads_while_default_stays_sdf() {
    let mut pool = ParticlePool::new(9);
    let uv = [0.25, 0.5, 0.75, 1.0];
    let textured = spec().with_atlas_frame(uv, 3);
    pool.emit(&spec(), [0.0, 0.0], 1);
    pool.emit(&textured, [16.0, 24.0], 1);

    let mut quads = Vec::with_capacity(2);
    pool.emit_into_layer(&mut quads, 5.0);
    assert_eq!(quads.len(), 2);
    assert_eq!(quads[0].flags[0], mp_render_2d::QUAD_MODE_SDF);
    assert_eq!(quads[1].flags[0], mp_render_2d::QUAD_MODE_SPRITE);
    assert_eq!(quads[1].flags[1], 3);
    assert_eq!(quads[1].uv_min_max, uv);
    assert_eq!(quads[1].params[2], 5.0);
}
