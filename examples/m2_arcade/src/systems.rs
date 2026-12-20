//! Fixed-tick gameplay systems in deterministic registration order.

use std::fmt::Write as _;

use mp_core::{DeterministicRng, StableId};
use mp_runtime::{GameApp, TouchPhase};
use mp_schema::{ShapeKind, ShapeSdf, SpriteRenderer, TextMsdf, Transform};

use crate::components::{
    Asteroid, Bullet, GameDirector, MAX_ASTEROIDS, MAX_BULLETS, Player, Pulse,
};

pub const ATLAS_REFERENCE: &str = "../assets/textures/star_sweeper.atlas.json";
const PLAYER_MIN_Y: f32 = 1660.0;
const PLAYER_MAX_Y: f32 = 2220.0;
const PLAYER_RADIUS: f32 = 48.0;
/// Top boundary cleared by the HUD panel (`y = 77..207`). Bullets deactivate
/// above this line and asteroids fade in below it so neither crosses the HUD.
const HUD_CLEAR_Y: f32 = 215.0;
const ASTEROID_FADE_PX: f32 = 70.0;
const PULSE_COOLDOWN_TICKS: u16 = 240;
const PULSE_DURATION_TICKS: u8 = 18;
const PULSE_MIN_SCALE: f32 = 0.25;
const PULSE_RADIUS: f32 = 360.0;
const PARKED_POS: f32 = -2000.0;
/// A pointer that stays inside this radius for at most `TAP_MAX_TICKS` is a tap.
const TAP_SLOP_PX: f32 = 24.0;
/// 250 ms at 60 Hz. The candidate counter saturates one past this bound.
const TAP_MAX_TICKS: u8 = 15;
const HINT_FADE_START_TICKS: u64 = 240;
const HINT_FADE_TICKS: u64 = 60;

fn director_entity(app: &GameApp) -> Option<mp_ecs::Entity> {
    app.find_named("director").and_then(|id| app.entity(id))
}

fn player_entity(app: &GameApp) -> Option<mp_ecs::Entity> {
    app.find_named("player").and_then(|id| app.entity(id))
}

fn sfx(app: &mut GameApp, clip: crate::audio::Clip, gain: f32) {
    if let Some(audio) = app.audio_mut() {
        // A full ring drops a non-essential effect rather than blocking gameplay.
        let _ = audio.play(mp_audio::ClipId(clip as u32), gain);
    }
}

fn sprite(frame: &str, z_layer: f32) -> SpriteRenderer {
    SpriteRenderer {
        atlas: ATLAS_REFERENCE.to_owned(),
        frame: frame.to_owned(),
        color: [1.0; 4],
        z_layer,
    }
}

/// Scene v1 contains built-ins only; attach custom state and preallocate fixed
/// entity pools after entities load.
///
/// Called every tick from `PreUpdate`, so it must be idempotent and
/// allocation-free once warmed. A hot reload can replace or despawn pooled
/// entities, so missing pool slots are repaired only when needed.
pub fn initialize(app: &mut GameApp) {
    let Some(director_entity) = director_entity(app) else {
        return;
    };

    if app
        .world()
        .world()
        .get::<&GameDirector>(director_entity)
        .is_err()
    {
        let director = GameDirector::new(app.rng().state());
        let _ = app
            .world_mut()
            .world_mut()
            .insert_one(director_entity, director);
        for name in ["score_text", "hp_text", "status_text"] {
            reserve_text_capacity(app, name, 32);
        }
    }
    if let Some(player) = player_entity(app)
        && app.world().world().get::<&Player>(player).is_err()
    {
        let _ = app
            .world_mut()
            .world_mut()
            .insert_one(player, Player::default());
    }
    if let Some(entity) = app.find_named("asteroid").and_then(|id| app.entity(id))
        && app.world().world().get::<&Asteroid>(entity).is_err()
    {
        let _ = app.world_mut().world_mut().insert_one(
            entity,
            Asteroid {
                velocity_x: 0.8,
                velocity_y: 3.2,
                radius: 58.0,
                hp: 3,
                active: true,
            },
        );
    }

    let (mut bullet_pool, mut bullet_len, mut asteroid_pool, mut asteroid_len, mut pulse_id) = {
        let world = app.world().world();
        let Ok(director) = world.get::<&GameDirector>(director_entity) else {
            return;
        };
        (
            director.bullet_pool,
            director.bullet_pool_len,
            director.asteroid_pool,
            director.asteroid_pool_len,
            director.pulse_id,
        )
    };

    // Fast path: once every pool slot exists in the world, steady-state ticks
    // touch zero heap allocations.
    let bullets_ok = bullet_len == MAX_BULLETS
        && bullet_pool[..bullet_len]
            .iter()
            .all(|id| app.entity(*id).is_some());
    let asteroids_ok = asteroid_len == MAX_ASTEROIDS
        && asteroid_pool[..asteroid_len]
            .iter()
            .all(|id| app.entity(*id).is_some());
    let pulse_ok = pulse_id.is_some_and(|id| app.entity(id).is_some());
    if bullets_ok && asteroids_ok && pulse_ok {
        return;
    }

    if !bullets_ok {
        let mut kept = 0_usize;
        for index in 0..bullet_len {
            let id = bullet_pool[index];
            if app.entity(id).is_some() {
                bullet_pool[kept] = id;
                kept += 1;
            }
        }
        bullet_len = kept;
        while bullet_len < MAX_BULLETS {
            let (id, entity) = app.spawn();
            let _ = app.world_mut().world_mut().insert(
                entity,
                (
                    Transform {
                        x: PARKED_POS,
                        y: PARKED_POS,
                        rot: 0.0,
                        scale_x: 0.0,
                        scale_y: 0.0,
                    },
                    sprite("bullet", 4.0),
                    Bullet {
                        velocity_y: -20.0,
                        radius: 10.0,
                        active: false,
                    },
                ),
            );
            bullet_pool[bullet_len] = id;
            bullet_len += 1;
        }
        bullet_pool[..bullet_len].sort();
    }

    if !asteroids_ok {
        let mut kept = 0_usize;
        for index in 0..asteroid_len {
            let id = asteroid_pool[index];
            if app.entity(id).is_some() {
                asteroid_pool[kept] = id;
                kept += 1;
            }
        }
        asteroid_len = kept;
        if let Some(scene_asteroid_id) = app.find_named("asteroid")
            && !asteroid_pool[..asteroid_len].contains(&scene_asteroid_id)
            && asteroid_len < MAX_ASTEROIDS
        {
            asteroid_pool[asteroid_len] = scene_asteroid_id;
            asteroid_len += 1;
        }
        while asteroid_len < MAX_ASTEROIDS {
            let (id, entity) = app.spawn();
            let _ = app.world_mut().world_mut().insert(
                entity,
                (
                    Transform {
                        x: PARKED_POS,
                        y: PARKED_POS,
                        rot: 0.0,
                        scale_x: 0.0,
                        scale_y: 0.0,
                    },
                    sprite("asteroid", 2.0),
                    Asteroid {
                        velocity_x: 0.0,
                        velocity_y: 0.0,
                        radius: 0.0,
                        hp: 0,
                        active: false,
                    },
                ),
            );
            asteroid_pool[asteroid_len] = id;
            asteroid_len += 1;
        }
        asteroid_pool[..asteroid_len].sort();
    }

    if !pulse_ok {
        let (id, entity) = app.spawn();
        let _ = app.world_mut().world_mut().insert(
            entity,
            (
                Transform {
                    x: 540.0,
                    y: 1200.0,
                    rot: 0.0,
                    scale_x: 0.0,
                    scale_y: 0.0,
                },
                ShapeSdf {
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
                },
                Pulse {
                    remaining_ticks: 0,
                    active: false,
                },
            ),
        );
        pulse_id = Some(id);
    }

    if let Ok(mut director) = app
        .world_mut()
        .world_mut()
        .get::<&mut GameDirector>(director_entity)
    {
        director.bullet_pool = bullet_pool;
        director.bullet_pool_len = bullet_len;
        director.asteroid_pool = asteroid_pool;
        director.asteroid_pool_len = asteroid_len;
        director.pulse_id = pulse_id;
    }
}

fn reserve_text_capacity(app: &mut GameApp, name: &str, min_capacity: usize) {
    let Some(entity) = app.find_named(name).and_then(|id| app.entity(id)) else {
        return;
    };
    if let Ok(mut text) = app.world_mut().world_mut().get::<&mut TextMsdf>(entity) {
        let missing = min_capacity.saturating_sub(text.text.capacity());
        if missing != 0 {
            text.text.reserve(missing);
        }
    }
}

fn deactivate_bullet(app: &mut GameApp, id: StableId) {
    let Some(entity) = app.entity(id) else {
        return;
    };
    let world = app.world_mut().world_mut();
    if let Ok(mut bullet) = world.get::<&mut Bullet>(entity) {
        bullet.active = false;
    }
    if let Ok(mut transform) = world.get::<&mut Transform>(entity) {
        transform.x = PARKED_POS;
        transform.y = PARKED_POS;
        transform.scale_x = 0.0;
        transform.scale_y = 0.0;
    }
}

fn deactivate_asteroid(app: &mut GameApp, id: StableId) {
    let Some(entity) = app.entity(id) else {
        return;
    };
    let world = app.world_mut().world_mut();
    if let Ok(mut asteroid) = world.get::<&mut Asteroid>(entity) {
        asteroid.active = false;
        asteroid.hp = 0;
        asteroid.velocity_x = 0.0;
        asteroid.velocity_y = 0.0;
    }
    if let Ok(mut transform) = world.get::<&mut Transform>(entity) {
        transform.x = PARKED_POS;
        transform.y = PARKED_POS;
        transform.rot = 0.0;
        transform.scale_x = 0.0;
        transform.scale_y = 0.0;
    }
    if let Ok(mut sprite) = world.get::<&mut SpriteRenderer>(entity) {
        sprite.color[3] = 1.0;
    }
}

fn deactivate_pulse(app: &mut GameApp, id: StableId) {
    let Some(entity) = app.entity(id) else {
        return;
    };
    let world = app.world_mut().world_mut();
    if let Ok(mut pulse) = world.get::<&mut Pulse>(entity) {
        pulse.active = false;
        pulse.remaining_ticks = 0;
    }
    if let Ok(mut transform) = world.get::<&mut Transform>(entity) {
        transform.scale_x = 0.0;
        transform.scale_y = 0.0;
    }
    if let Ok(mut shape) = world.get::<&mut ShapeSdf>(entity) {
        shape.fill[3] = 0.0;
        shape.border[3] = 0.0;
    }
}

fn restart(app: &mut GameApp) {
    let Some(director_entity) = director_entity(app) else {
        return;
    };
    let (
        initial_rng_state,
        bullet_pool,
        bullet_pool_len,
        asteroid_pool,
        asteroid_pool_len,
        pulse_id,
    ) = {
        let world = app.world().world();
        let director = world
            .get::<&GameDirector>(director_entity)
            .expect("director state exists");
        (
            director.initial_rng_state,
            director.bullet_pool,
            director.bullet_pool_len,
            director.asteroid_pool,
            director.asteroid_pool_len,
            director.pulse_id,
        )
    };
    for id in bullet_pool.iter().take(bullet_pool_len).copied() {
        deactivate_bullet(app, id);
    }
    for id in asteroid_pool.iter().take(asteroid_pool_len).copied() {
        deactivate_asteroid(app, id);
    }
    if let Some(id) = pulse_id {
        deactivate_pulse(app, id);
    }

    *app.rng_mut() = DeterministicRng::from_state(initial_rng_state);
    if let Some(player_entity) = player_entity(app) {
        if let Ok(mut player) = app
            .world_mut()
            .world_mut()
            .get::<&mut Player>(player_entity)
        {
            *player = Player::default();
        }
        if let Ok(mut transform) = app
            .world_mut()
            .world_mut()
            .get::<&mut Transform>(player_entity)
        {
            transform.x = 540.0;
            transform.y = 2070.0;
            transform.rot = 0.0;
        }
    }
    if let Ok(mut director) = app
        .world_mut()
        .world_mut()
        .get::<&mut GameDirector>(director_entity)
    {
        let initial_rng_state = director.initial_rng_state;
        let displayed_score = director.displayed_score;
        let displayed_hp = director.displayed_hp;
        let displayed_game_over = director.displayed_game_over;
        *director = GameDirector::new(initial_rng_state);
        director.displayed_score = displayed_score;
        director.displayed_hp = displayed_hp;
        director.displayed_game_over = displayed_game_over;
        director.bullet_pool = bullet_pool;
        director.bullet_pool_len = bullet_pool_len;
        director.asteroid_pool = asteroid_pool;
        director.asteroid_pool_len = asteroid_pool_len;
        director.pulse_id = pulse_id;
    }
}

/// Forget every tracked pointer after a lifecycle pause or focus loss.
///
/// The platform suppresses the matching `Up` when it pauses or covers the
/// activity, so without this the next `Down` would look like a second finger
/// and fire a bomb instead of arming steering.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn release_touch_pointers(app: &mut GameApp) {
    let Some(player_entity) = player_entity(app) else {
        return;
    };
    if let Ok(mut player) = app
        .world_mut()
        .world_mut()
        .get::<&mut Player>(player_entity)
    {
        player.drag_pointer = None;
        player.tap_pointer = None;
    }
}

/// Read multi-touch, drive the ship, and request bombs or restart.
///
/// Pulse input is a state machine rather than an instant `Down` reaction:
/// a short stationary tap anywhere pulses on release, a drag only steers, and a
/// second finger pulses immediately. This keeps drag-start clicks from firing
/// the bomb and makes desktop right-click/Space (a synthetic `Down`+`Up` in one
/// tick) behave like a real quick tap.
pub fn input_and_restart(app: &mut GameApp) {
    let Some(director_entity) = director_entity(app) else {
        return;
    };
    let Some(player_entity) = player_entity(app) else {
        return;
    };

    for index in 0..app.touch_events().len() {
        let event = app.touch_events()[index];
        let game_over = app
            .world()
            .world()
            .get::<&GameDirector>(director_entity)
            .map(|director| director.game_over)
            .unwrap_or(true);
        if game_over {
            if event.phase == TouchPhase::Down
                && let Ok(mut director) = app
                    .world_mut()
                    .world_mut()
                    .get::<&mut GameDirector>(director_entity)
            {
                director.restart_requested = true;
            }
            continue;
        }

        let mut pulse = false;
        {
            let world = app.world_mut().world_mut();
            let Ok(mut player) = world.get::<&mut Player>(player_entity) else {
                continue;
            };
            match event.phase {
                TouchPhase::Down => {
                    if player.drag_pointer.is_some() || player.tap_pointer.is_some() {
                        // A second finger is an unambiguous bomb gesture.
                        player.tap_pointer = None;
                        pulse = true;
                    } else {
                        player.tap_pointer = Some(event.pointer_id);
                        player.tap_start_x = event.x;
                        player.tap_start_y = event.y;
                        player.tap_ticks = 0;
                        if event.y >= PLAYER_MIN_Y {
                            // Arm steering but wait for movement before setting
                            // a target, so a quick tap cannot teleport the ship.
                            player.drag_pointer = Some(event.pointer_id);
                        }
                    }
                }
                TouchPhase::Move => {
                    if player.drag_pointer == Some(event.pointer_id) {
                        if player.tap_pointer == Some(event.pointer_id) {
                            let dx = event.x - player.tap_start_x;
                            let dy = event.y - player.tap_start_y;
                            if dx * dx + dy * dy > TAP_SLOP_PX * TAP_SLOP_PX {
                                player.tap_pointer = None;
                            }
                        }
                        if player.tap_pointer != Some(event.pointer_id) {
                            player.target_x = event.x;
                            player.target_y = event.y;
                        }
                    } else if player.tap_pointer == Some(event.pointer_id) {
                        let dx = event.x - player.tap_start_x;
                        let dy = event.y - player.tap_start_y;
                        if dx * dx + dy * dy > TAP_SLOP_PX * TAP_SLOP_PX {
                            player.tap_pointer = None;
                        }
                    }
                }
                TouchPhase::Up | TouchPhase::Cancel => {
                    if event.phase == TouchPhase::Cancel {
                        // The platform cancelled the touch stream (gesture
                        // takeover, call overlay). No `Up` follows, so forget
                        // every pointer instead of wedging the ship into
                        // bomb-only mode.
                        player.tap_pointer = None;
                        player.drag_pointer = None;
                    } else if player.tap_pointer == Some(event.pointer_id) {
                        let dx = event.x - player.tap_start_x;
                        let dy = event.y - player.tap_start_y;
                        let quick = player.tap_ticks <= TAP_MAX_TICKS
                            && dx * dx + dy * dy <= TAP_SLOP_PX * TAP_SLOP_PX;
                        player.tap_pointer = None;
                        pulse = quick;
                    }
                    if event.phase == TouchPhase::Up
                        && player.drag_pointer == Some(event.pointer_id)
                    {
                        player.drag_pointer = None;
                    }
                }
            }
        }
        if pulse
            && let Ok(mut director) = app
                .world_mut()
                .world_mut()
                .get::<&mut GameDirector>(director_entity)
        {
            director.pulse_requested = true;
        }
    }

    if let Ok(mut player) = app
        .world_mut()
        .world_mut()
        .get::<&mut Player>(player_entity)
        && player.tap_pointer.is_some()
    {
        // Saturate one past the limit so a held pointer stops looking like
        // a tap without overflowing on a very long press.
        player.tap_ticks = player
            .tap_ticks
            .saturating_add(1)
            .min(TAP_MAX_TICKS.saturating_add(1));
    }

    let should_restart = app
        .world()
        .world()
        .get::<&GameDirector>(director_entity)
        .map(|director| director.restart_requested)
        .unwrap_or(false);
    if should_restart {
        restart(app);
    }
}

/// Auto-fire and deterministic asteroid spawning from preallocated pools.
pub fn spawn_and_fire(app: &mut GameApp) {
    let Some(director_entity) = director_entity(app) else {
        return;
    };
    let Some(player_entity) = player_entity(app) else {
        return;
    };
    let (
        game_over,
        fire,
        spawn,
        asteroid_index,
        bullet_pool,
        bullet_len,
        asteroid_pool,
        asteroid_len,
    ) = {
        let world = app.world().world();
        let Ok(mut director) = world.get::<&mut GameDirector>(director_entity) else {
            return;
        };
        if director.game_over {
            (
                true,
                false,
                false,
                0,
                director.bullet_pool,
                director.bullet_pool_len,
                director.asteroid_pool,
                director.asteroid_pool_len,
            )
        } else {
            director.elapsed_ticks = director.elapsed_ticks.wrapping_add(1);
            director.pulse_cooldown = director.pulse_cooldown.saturating_sub(1);
            director.fire_countdown = director.fire_countdown.saturating_sub(1);
            director.spawn_countdown = director.spawn_countdown.saturating_sub(1);
            let fire = director.fire_countdown == 0;
            let spawn = director.spawn_countdown == 0;
            if fire {
                director.fire_countdown = 11;
            }
            if spawn {
                // Slowly ramps from one rock per second to two per second.
                director.spawn_countdown = if director.elapsed_ticks < 3_600 {
                    60
                } else {
                    30
                };
            }
            (
                false,
                fire,
                spawn,
                director.elapsed_ticks,
                director.bullet_pool,
                director.bullet_pool_len,
                director.asteroid_pool,
                director.asteroid_pool_len,
            )
        }
    };
    if game_over {
        return;
    }

    if fire {
        let free_bullet = bullet_pool.iter().take(bullet_len).copied().find(|id| {
            app.entity(*id).is_some_and(|entity| {
                app.world()
                    .world()
                    .get::<&Bullet>(entity)
                    .is_ok_and(|bullet| !bullet.active)
            })
        });
        if let Some(bullet_id) = free_bullet {
            let position = app
                .world()
                .world()
                .get::<&Transform>(player_entity)
                .map(|transform| (transform.x, transform.y - 82.0))
                .ok();
            if let (Some((x, y)), Some(entity)) = (position, app.entity(bullet_id)) {
                let world = app.world_mut().world_mut();
                if let Ok(mut transform) = world.get::<&mut Transform>(entity) {
                    transform.x = x;
                    transform.y = y;
                    transform.rot = 0.0;
                    transform.scale_x = 1.0;
                    transform.scale_y = 1.0;
                }
                if let Ok(mut bullet) = world.get::<&mut Bullet>(entity) {
                    bullet.velocity_y = -20.0;
                    bullet.radius = 10.0;
                    bullet.active = true;
                }
                sfx(app, crate::audio::Clip::Shot, 0.22);
            }
        }
    }

    if spawn {
        let free_asteroid = asteroid_pool.iter().take(asteroid_len).copied().find(|id| {
            app.entity(*id).is_some_and(|entity| {
                app.world()
                    .world()
                    .get::<&Asteroid>(entity)
                    .is_ok_and(|asteroid| !asteroid.active)
            })
        });
        if let Some(asteroid_id) = free_asteroid {
            let x = 90.0 + app.rng_mut().next_f32() * 900.0;
            let velocity_x = app.rng_mut().next_range(-18, 18) as f32 * 0.1;
            let size_roll = app.rng_mut().next_below(3);
            let (radius, scale, hp) = match size_roll {
                0 => (38.0, 0.68, 1),
                1 => (52.0, 0.9, 2),
                _ => (68.0, 1.15, 4),
            };
            let speed_bias = (asteroid_index / 1_800).min(6) as f32 * 0.25;
            let rotation = app.rng_mut().next_f32() * std::f32::consts::TAU;
            if let Some(entity) = app.entity(asteroid_id) {
                let world = app.world_mut().world_mut();
                if let Ok(mut transform) = world.get::<&mut Transform>(entity) {
                    transform.x = x;
                    transform.y = HUD_CLEAR_Y;
                    transform.rot = rotation;
                    transform.scale_x = scale;
                    transform.scale_y = scale;
                }
                if let Ok(mut sprite) = world.get::<&mut SpriteRenderer>(entity) {
                    sprite.color[3] = 0.0;
                }
                if let Ok(mut asteroid) = world.get::<&mut Asteroid>(entity) {
                    asteroid.velocity_x = velocity_x;
                    asteroid.velocity_y = 2.7 + speed_bias + size_roll as f32 * 0.35;
                    asteroid.radius = radius;
                    asteroid.hp = hp;
                    asteroid.active = true;
                }
            }
        }
    }
}

/// Integrate movement and pulse animation in fixed deterministic order.
pub fn move_entities(app: &mut GameApp) {
    if let Some(player_entity) = player_entity(app) {
        let world = app.world().world();
        if let (Ok(mut player), Ok(mut transform)) = (
            world.get::<&mut Player>(player_entity),
            world.get::<&mut Transform>(player_entity),
        ) {
            player.invulnerable_ticks = player.invulnerable_ticks.saturating_sub(1);
            let target_x = player.target_x.clamp(70.0, 1010.0);
            let target_y = player.target_y.clamp(PLAYER_MIN_Y, PLAYER_MAX_Y);
            transform.x += (target_x - transform.x) * 0.32;
            transform.y += (target_y - transform.y) * 0.32;
            // Defense in depth: any future direct writer still cannot push the
            // ship outside the fixed steering zone.
            transform.x = transform.x.clamp(70.0, 1010.0);
            transform.y = transform.y.clamp(PLAYER_MIN_Y, PLAYER_MAX_Y);
            transform.rot = (target_x - transform.x) * -0.0008;
        }
    }

    let (bullet_pool, bullet_len, asteroid_pool, asteroid_len, pulse_id) = {
        let Some(director_entity) = director_entity(app) else {
            return;
        };
        let world = app.world().world();
        let Ok(director) = world.get::<&GameDirector>(director_entity) else {
            return;
        };
        (
            director.bullet_pool,
            director.bullet_pool_len,
            director.asteroid_pool,
            director.asteroid_pool_len,
            director.pulse_id,
        )
    };

    for id in bullet_pool.iter().take(bullet_len).copied() {
        let Some(entity) = app.entity(id) else {
            continue;
        };
        let world = app.world_mut().world_mut();
        if let (Ok(bullet), Ok(mut transform)) = (
            world.get::<&Bullet>(entity),
            world.get::<&mut Transform>(entity),
        ) && bullet.active
        {
            transform.y += bullet.velocity_y;
        }
    }

    for id in asteroid_pool.iter().take(asteroid_len).copied() {
        let Some(entity) = app.entity(id) else {
            continue;
        };
        let world = app.world_mut().world_mut();
        if let (Ok(asteroid), Ok(mut transform)) = (
            world.get::<&Asteroid>(entity),
            world.get::<&mut Transform>(entity),
        ) {
            if !asteroid.active {
                continue;
            }
            transform.x += asteroid.velocity_x;
            transform.y += asteroid.velocity_y;
            transform.rot += asteroid.velocity_x * 0.004;
            if transform.x < 45.0 || transform.x > 1035.0 {
                transform.x = transform.x.clamp(45.0, 1035.0);
            }
            let alpha = ((transform.y - HUD_CLEAR_Y) / ASTEROID_FADE_PX).clamp(0.0, 1.0);
            if let Ok(mut sprite) = world.get::<&mut SpriteRenderer>(entity) {
                sprite.color[3] = alpha;
            }
        }
    }

    if let Some(id) = pulse_id
        && let Some(entity) = app.entity(id)
    {
        let world = app.world_mut().world_mut();
        if let (Ok(pulse), Ok(mut transform), Ok(mut shape)) = (
            world.get::<&Pulse>(entity),
            world.get::<&mut Transform>(entity),
            world.get::<&mut ShapeSdf>(entity),
        ) && pulse.active
        {
            let elapsed = PULSE_DURATION_TICKS.saturating_sub(pulse.remaining_ticks);
            let t = (elapsed as f32 / PULSE_DURATION_TICKS as f32).clamp(0.0, 1.0);
            let scale = PULSE_MIN_SCALE + (1.0 - PULSE_MIN_SCALE) * t;
            let fade = (1.0 - t).clamp(0.0, 1.0);
            transform.scale_x = scale;
            transform.scale_y = scale;
            shape.fill[3] = 0.16 * fade;
            shape.border[3] = 0.95 * fade;
        }
    }
}

fn activate_pulse(app: &mut GameApp, pulse_id: Option<StableId>, x: f32, y: f32) {
    let Some(id) = pulse_id else {
        return;
    };
    let Some(entity) = app.entity(id) else {
        return;
    };
    // Keep the entire ring on the canvas; the player can reach the bottom edge,
    // which would otherwise clip the circle into a flat oval.
    let (canvas_w, canvas_h) = app.canvas_size();
    let max_x = (canvas_w as f32 - PULSE_RADIUS).max(PULSE_RADIUS);
    let max_y = (canvas_h as f32 - PULSE_RADIUS).max(PULSE_RADIUS);
    let x = x.clamp(PULSE_RADIUS, max_x);
    let y = y.clamp(PULSE_RADIUS, max_y);

    let world = app.world_mut().world_mut();
    if let Ok(mut transform) = world.get::<&mut Transform>(entity) {
        transform.x = x;
        transform.y = y;
        transform.rot = 0.0;
        transform.scale_x = PULSE_MIN_SCALE;
        transform.scale_y = PULSE_MIN_SCALE;
    }
    if let Ok(mut shape) = world.get::<&mut ShapeSdf>(entity) {
        shape.fill[3] = 0.16;
        shape.border[3] = 0.95;
    }
    if let Ok(mut pulse) = world.get::<&mut Pulse>(entity) {
        pulse.remaining_ticks = PULSE_DURATION_TICKS;
        pulse.active = true;
    }
}

/// Resolve bullet, bomb, and player impacts in deterministic [`StableId`] order.
pub fn collide(app: &mut GameApp) {
    let Some(director_entity) = director_entity(app) else {
        return;
    };
    let Some(player_entity) = player_entity(app) else {
        return;
    };

    let (
        game_over,
        pulse_triggered,
        bullet_pool,
        bullet_len,
        asteroid_pool,
        asteroid_len,
        pulse_id,
    ) = {
        let world = app.world().world();
        let Ok(mut director) = world.get::<&mut GameDirector>(director_entity) else {
            return;
        };
        if director.game_over {
            return;
        }
        let pulse_triggered = if director.pulse_requested {
            director.pulse_requested = false;
            if director.pulse_cooldown == 0 {
                director.pulse_cooldown = PULSE_COOLDOWN_TICKS;
                true
            } else {
                false
            }
        } else {
            false
        };
        (
            director.game_over,
            pulse_triggered,
            director.bullet_pool,
            director.bullet_pool_len,
            director.asteroid_pool,
            director.asteroid_pool_len,
            director.pulse_id,
        )
    };
    if game_over {
        return;
    }

    if pulse_triggered {
        let pulse_pos = app
            .world()
            .world()
            .get::<&Transform>(player_entity)
            .map(|transform| (transform.x, transform.y))
            .ok();
        let Some((x, y)) = pulse_pos else {
            return;
        };
        let radius_sq = PULSE_RADIUS * PULSE_RADIUS;
        let mut kills = 0_u32;
        for id in asteroid_pool.iter().take(asteroid_len).copied() {
            let in_range = app.entity(id).is_some_and(|entity| {
                let world = app.world().world();
                let Ok(asteroid) = world.get::<&Asteroid>(entity) else {
                    return false;
                };
                if !asteroid.active || asteroid.hp == 0 {
                    return false;
                }
                let Ok(transform) = world.get::<&Transform>(entity) else {
                    return false;
                };
                let dx = transform.x - x;
                let dy = transform.y - y;
                dx * dx + dy * dy <= radius_sq
            });
            if in_range {
                deactivate_asteroid(app, id);
                kills = kills.saturating_add(1);
            }
        }
        if let Ok(mut director) = app
            .world_mut()
            .world_mut()
            .get::<&mut GameDirector>(director_entity)
        {
            director.score = director.score.saturating_add(kills.saturating_mul(25));
        }
        activate_pulse(app, pulse_id, x, y);
        sfx(app, crate::audio::Clip::Pulse, 0.65);
        return;
    }

    let mut bullet_impacts = 0_u32;
    let mut asteroid_kills = 0_u32;
    let mut score_gain = 0_u32;

    for bullet_id in bullet_pool.iter().take(bullet_len).copied() {
        let Some(bullet_entity) = app.entity(bullet_id) else {
            continue;
        };
        let bullet_data = {
            let world = app.world().world();
            match (
                world.get::<&Bullet>(bullet_entity),
                world.get::<&Transform>(bullet_entity),
            ) {
                (Ok(bullet), Ok(transform)) if bullet.active => {
                    Some((transform.x, transform.y, bullet.radius))
                }
                _ => None,
            }
        };
        let Some((bx, by, bullet_radius)) = bullet_data else {
            continue;
        };

        let mut hit_asteroid: Option<(StableId, mp_ecs::Entity)> = None;
        for asteroid_id in asteroid_pool.iter().take(asteroid_len).copied() {
            let Some(asteroid_entity) = app.entity(asteroid_id) else {
                continue;
            };
            let world = app.world().world();
            let (Ok(asteroid), Ok(transform)) = (
                world.get::<&Asteroid>(asteroid_entity),
                world.get::<&Transform>(asteroid_entity),
            ) else {
                continue;
            };
            if !asteroid.active || asteroid.hp == 0 {
                continue;
            }
            let dx = bx - transform.x;
            let dy = by - transform.y;
            let radius = bullet_radius + asteroid.radius;
            if dx * dx + dy * dy <= radius * radius {
                hit_asteroid = Some((asteroid_id, asteroid_entity));
                break;
            }
        }
        let Some((asteroid_id, asteroid_entity)) = hit_asteroid else {
            continue;
        };

        deactivate_bullet(app, bullet_id);
        bullet_impacts = bullet_impacts.saturating_add(1);
        let killed = {
            let world = app.world_mut().world_mut();
            if let Ok(mut asteroid) = world.get::<&mut Asteroid>(asteroid_entity) {
                asteroid.hp = asteroid.hp.saturating_sub(1);
                asteroid.hp == 0
            } else {
                false
            }
        };
        if killed {
            deactivate_asteroid(app, asteroid_id);
            score_gain = score_gain.saturating_add(100);
            asteroid_kills = asteroid_kills.saturating_add(1);
        }
    }

    let (player_hit, triggered_game_over) = collide_player_with_world(
        app,
        director_entity,
        player_entity,
        &asteroid_pool[..asteroid_len],
    );

    if score_gain > 0
        && let Ok(mut director) = app
            .world_mut()
            .world_mut()
            .get::<&mut GameDirector>(director_entity)
    {
        director.score = director.score.saturating_add(score_gain);
    }

    if asteroid_kills > 0 {
        sfx(app, crate::audio::Clip::Explosion, 0.5);
    } else if bullet_impacts > 0 || player_hit {
        sfx(app, crate::audio::Clip::Impact, 0.4);
    }
    if triggered_game_over {
        sfx(app, crate::audio::Clip::GameOver, 0.65);
    }
}

fn collide_player_with_world(
    app: &mut GameApp,
    director_entity: mp_ecs::Entity,
    player_entity: mp_ecs::Entity,
    asteroid_pool: &[StableId],
) -> (bool, bool) {
    let player_pos = {
        let world = app.world().world();
        let invulnerable = world
            .get::<&Player>(player_entity)
            .map(|player| player.invulnerable_ticks != 0)
            .unwrap_or(true);
        if invulnerable {
            return (false, false);
        }
        world
            .get::<&Transform>(player_entity)
            .map(|transform| (transform.x, transform.y))
            .ok()
    };
    let Some((player_x, player_y)) = player_pos else {
        return (false, false);
    };

    let mut impact = None;
    for asteroid_id in asteroid_pool.iter().copied() {
        let Some(entity) = app.entity(asteroid_id) else {
            continue;
        };
        let world = app.world().world();
        let (Ok(asteroid), Ok(transform)) = (
            world.get::<&Asteroid>(entity),
            world.get::<&Transform>(entity),
        ) else {
            continue;
        };
        if !asteroid.active || asteroid.hp == 0 {
            continue;
        }
        let dx = player_x - transform.x;
        let dy = player_y - transform.y;
        let radius = PLAYER_RADIUS + asteroid.radius;
        if dx * dx + dy * dy <= radius * radius {
            impact = Some(asteroid_id);
            break;
        }
    }

    let Some(asteroid_id) = impact else {
        return (false, false);
    };
    deactivate_asteroid(app, asteroid_id);
    let world = app.world_mut().world_mut();
    let mut game_over = false;
    if let Ok(mut director) = world.get::<&mut GameDirector>(director_entity) {
        director.hp = director.hp.saturating_sub(1);
        if director.hp == 0 {
            director.game_over = true;
            game_over = true;
        }
    }
    if let Ok(mut player) = world.get::<&mut Player>(player_entity) {
        player.invulnerable_ticks = 120;
    }
    (true, game_over)
}

fn update_text(app: &mut GameApp, name: &str, write_value: impl FnOnce(&mut String)) {
    let Some(entity) = app.find_named(name).and_then(|id| app.entity(id)) else {
        return;
    };
    if let Ok(mut text) = app.world_mut().world_mut().get::<&mut TextMsdf>(entity) {
        text.text.clear();
        let missing_capacity = 32_usize.saturating_sub(text.text.capacity());
        if missing_capacity != 0 {
            text.text.reserve(missing_capacity);
        }
        write_value(&mut text.text);
    }
}

/// Deactivate expired/offscreen pooled entities and update strings only when dirty.
pub fn cleanup_and_hud(app: &mut GameApp) {
    let Some(director_entity) = director_entity(app) else {
        return;
    };
    let (bullet_pool, bullet_len, asteroid_pool, asteroid_len, pulse_id) = {
        let world = app.world().world();
        let Ok(director) = world.get::<&GameDirector>(director_entity) else {
            return;
        };
        (
            director.bullet_pool,
            director.bullet_pool_len,
            director.asteroid_pool,
            director.asteroid_pool_len,
            director.pulse_id,
        )
    };

    for id in bullet_pool.iter().take(bullet_len).copied() {
        let offscreen = app.entity(id).is_some_and(|entity| {
            let world = app.world().world();
            matches!(
                (world.get::<&Bullet>(entity), world.get::<&Transform>(entity)),
                (Ok(bullet), Ok(transform)) if bullet.active && transform.y < HUD_CLEAR_Y
            )
        });
        if offscreen {
            deactivate_bullet(app, id);
        }
    }

    for id in asteroid_pool.iter().take(asteroid_len).copied() {
        let offscreen = app.entity(id).is_some_and(|entity| {
            let world = app.world().world();
            matches!(
                (world.get::<&Asteroid>(entity), world.get::<&Transform>(entity)),
                (Ok(asteroid), Ok(transform)) if asteroid.active && transform.y > 2520.0
            )
        });
        if offscreen {
            deactivate_asteroid(app, id);
        }
    }

    if let Some(id) = pulse_id {
        let deactivate = if let Some(entity) = app.entity(id) {
            let world = app.world_mut().world_mut();
            if let Ok(mut pulse) = world.get::<&mut Pulse>(entity) {
                if pulse.active {
                    pulse.remaining_ticks = pulse.remaining_ticks.saturating_sub(1);
                    pulse.remaining_ticks == 0
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };
        if deactivate {
            deactivate_pulse(app, id);
        }
    }

    let (score, hp, game_over, dirty, elapsed_ticks) = {
        let world = app.world().world();
        let Ok(mut director) = world.get::<&mut GameDirector>(director_entity) else {
            return;
        };
        let dirty = director.displayed_score != director.score
            || director.displayed_hp != director.hp
            || director.displayed_game_over != director.game_over;
        director.displayed_score = director.score;
        director.displayed_hp = director.hp;
        director.displayed_game_over = director.game_over;
        (
            director.score,
            director.hp,
            director.game_over,
            dirty,
            director.elapsed_ticks,
        )
    };

    // Title/help fade once play has been running for four seconds. This is a
    // pure function of elapsed ticks, so replay deterministic state is stable.
    let fade = (elapsed_ticks.saturating_sub(HINT_FADE_START_TICKS) as f32
        / HINT_FADE_TICKS as f32)
        .clamp(0.0, 1.0);
    set_text_alpha(app, "title_text", 0.85 * (1.0 - fade));
    set_text_alpha(app, "help_text", 0.90 * (1.0 - fade));

    if !dirty {
        return;
    }
    update_text(app, "score_text", |text| {
        let _ = write!(text, "SCORE {score:06}");
    });
    update_text(app, "hp_text", |text| {
        let _ = write!(text, "HP {hp}");
    });
    update_text(app, "status_text", |text| {
        if game_over {
            text.push_str("GAME OVER - TAP TO RESTART");
        }
    });
}

/// Adjust only the alpha channel of a text entity. Allocation free.
fn set_text_alpha(app: &mut GameApp, name: &str, alpha: f32) {
    let Some(entity) = app.find_named(name).and_then(|id| app.entity(id)) else {
        return;
    };
    if let Ok(mut text) = app.world_mut().world_mut().get::<&mut TextMsdf>(entity) {
        let alpha = alpha.clamp(0.0, 1.0);
        // Skip sub-threshold writes; the pre-fade values already match.
        if (text.color[3] - alpha).abs() > 0.001 {
            text.color[3] = alpha;
        }
    }
}
