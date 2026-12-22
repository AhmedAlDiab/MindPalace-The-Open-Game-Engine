//! Rebuild the director's non-serialized indices without restarting live entities.
use super::{PARKED_POS, PULSE_RADIUS, sprite};
use crate::components::{Asteroid, Bullet, GameDirector, MAX_ASTEROIDS, MAX_BULLETS, Pulse};
use mp_core::StableId;
use mp_runtime::GameApp;
use mp_schema::{ShapeKind, ShapeSdf, Transform};

/// Private provenance, deliberately not registered as serialized game state.
struct SpawnedAsteroid;

// While the authored rock was absent, its place may have been filled by a
// spawned one. Only retire entities created by this pool, never by ID alone.
fn restore_authored(app: &mut GameApp, authored: StableId) {
    let world = app.world();
    let mut count = 0;
    let mut inactive = None;
    let mut active = None;
    for id in world.ids() {
        let Ok(rock) = world.get::<&Asteroid>(id) else {
            continue;
        };
        count += 1;
        if world.get::<&SpawnedAsteroid>(id).is_ok() {
            if rock.active {
                active = Some(id);
            } else {
                inactive = Some(id);
            }
        }
    }
    if count >= MAX_ASTEROIDS
        && let Some(id) = inactive.or(active)
    {
        // Prefer the newest parked slot. If every rock is in flight, move the
        // displaced rock's full gameplay and presentation state to the scene ID.
        if inactive.is_none() {
            let world = app.world_mut();
            let rock = world.remove::<Asteroid>(id).unwrap();
            world.insert(authored, rock).unwrap();
            if let Ok(transform) = world.remove::<Transform>(id) {
                world.insert(authored, transform).unwrap();
            }
            if let Ok(sprite) = world.remove::<mp_schema::SpriteRenderer>(id) {
                world.insert(authored, sprite).unwrap();
            }
            app.despawn(id);
            return;
        }
        app.despawn(id);
    }
    app.world_mut()
        .insert(
            authored,
            Asteroid {
                velocity_x: 0.8,
                velocity_y: 3.2,
                radius: 58.0,
                hp: 3,
                active: true,
            },
        )
        .expect("named asteroid exists");
}

fn ready(app: &GameApp, director: &GameDirector, authored: Option<StableId>) -> bool {
    let world = app.world();
    director.bullet_pool_len == MAX_BULLETS
        && director.asteroid_pool_len == MAX_ASTEROIDS
        && director.bullet_pool.is_sorted_by(|a, b| a < b)
        && director.asteroid_pool.is_sorted_by(|a, b| a < b)
        && authored.is_none_or(|id| director.asteroid_pool.binary_search(&id).is_ok())
        && director
            .pulse_id
            .is_some_and(|id| world.get::<&Pulse>(id).is_ok())
        && director
            .bullet_pool
            .iter()
            .all(|&id| world.get::<&Bullet>(id).is_ok())
        && director
            .asteroid_pool
            .iter()
            .all(|&id| world.get::<&Asteroid>(id).is_ok())
}

pub(super) fn repair(app: &mut GameApp, entity: mp_ecs::Entity) {
    let authored = app
        .find_named("asteroid")
        .filter(|&id| app.entity(id).is_some());
    {
        let Ok(director) = app.world().world().get::<&GameDirector>(entity) else {
            return;
        };
        if ready(app, &director, authored) {
            return;
        }
    }

    let mut bullets = [StableId(0); MAX_BULLETS];
    let mut asteroids = [StableId(0); MAX_ASTEROIDS];
    let (mut bullet_len, mut asteroid_len) = (0, 0);
    let mut pulse = None;
    // Reserve one place even if a reloaded authored entity has a high ID.
    if let Some(id) = authored {
        if app.world().get::<&Asteroid>(id).is_err() {
            restore_authored(app, id);
        }
        asteroids[0] = id;
        asteroid_len = 1;
    }
    let world = app.world();
    for id in world.ids() {
        if bullet_len < MAX_BULLETS && world.get::<&Bullet>(id).is_ok() {
            bullets[bullet_len] = id;
            bullet_len += 1;
        }
        if asteroid_len < MAX_ASTEROIDS
            && Some(id) != authored
            && world.get::<&Asteroid>(id).is_ok()
        {
            asteroids[asteroid_len] = id;
            asteroid_len += 1;
        }
        if pulse.is_none() && world.get::<&Pulse>(id).is_ok() {
            pulse = Some(id);
        }
    }

    // New IDs are monotonic. Keep the original bullet, asteroid, pulse spawn order.
    for slot in &mut bullets[bullet_len..] {
        *slot = spawn_bullet(app);
    }
    for slot in &mut asteroids[asteroid_len..] {
        *slot = spawn_asteroid(app);
    }
    asteroids.sort_unstable();
    let pulse = pulse.unwrap_or_else(|| spawn_pulse(app));
    let mut director = app
        .world()
        .world()
        .get::<&mut GameDirector>(entity)
        .unwrap();
    director.bullet_pool = bullets;
    director.bullet_pool_len = MAX_BULLETS;
    director.asteroid_pool = asteroids;
    director.asteroid_pool_len = MAX_ASTEROIDS;
    director.pulse_id = Some(pulse);
}

fn parked() -> Transform {
    Transform {
        x: PARKED_POS,
        y: PARKED_POS,
        rot: 0.0,
        scale_x: 0.0,
        scale_y: 0.0,
    }
}

fn spawn_bullet(app: &mut GameApp) -> StableId {
    let (id, entity) = app.spawn();
    let bullet = Bullet {
        velocity_y: -20.0,
        radius: 10.0,
        active: false,
    };
    app.world_mut()
        .world_mut()
        .insert(entity, (parked(), sprite("bullet", 4.0), bullet))
        .unwrap();
    id
}

fn spawn_asteroid(app: &mut GameApp) -> StableId {
    let (id, entity) = app.spawn();
    let asteroid = Asteroid {
        velocity_x: 0.0,
        velocity_y: 0.0,
        radius: 0.0,
        hp: 0,
        active: false,
    };
    app.world_mut()
        .world_mut()
        .insert(
            entity,
            (parked(), sprite("asteroid", 2.0), asteroid, SpawnedAsteroid),
        )
        .unwrap();
    id
}

fn spawn_pulse(app: &mut GameApp) -> StableId {
    let (id, entity) = app.spawn();
    let transform = Transform {
        x: 540.0,
        y: 1200.0,
        ..parked()
    };
    let shape = ShapeSdf {
        z_layer: 0.0,
        shape: ShapeKind::Circle,
        size: [720.0, 720.0],
        corner_radius: PULSE_RADIUS,
        fill: [0.12, 0.75, 1.0, 0.0],
        border: [0.45, 0.95, 1.0, 0.0],
        border_width: 14.0,
        shadow_feather: 0.0,
        shadow_offset: [0.0, 0.0],
        shadow_strength: 0.0,
        clip_rect: None,
    };
    let pulse = Pulse {
        remaining_ticks: 0,
        active: false,
    };
    app.world_mut()
        .world_mut()
        .insert(entity, (transform, shape, pulse))
        .unwrap();
    id
}
