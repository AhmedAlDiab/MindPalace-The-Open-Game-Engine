//! Serializable gameplay components. Capacities are allocated once on startup.

use mp_core::StableId;
use serde::{Deserialize, Serialize};

pub const MAX_BULLETS: usize = 96;
pub const MAX_ASTEROIDS: usize = 48;

/// Steering and post-hit invulnerability for the player ship.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Player {
    pub drag_pointer: Option<u32>,
    pub target_x: f32,
    pub target_y: f32,
    pub invulnerable_ticks: u16,
    /// Pointer currently eligible to become a quick-tap pulse.
    pub tap_pointer: Option<u32>,
    pub tap_start_x: f32,
    pub tap_start_y: f32,
    pub tap_ticks: u8,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            drag_pointer: None,
            target_x: 540.0,
            target_y: 2070.0,
            invulnerable_ticks: 0,
            tap_pointer: None,
            tap_start_x: 0.0,
            tap_start_y: 0.0,
            tap_ticks: 0,
        }
    }
}

/// One pooled auto-fired projectile and its collision radius.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Bullet {
    pub velocity_y: f32,
    pub radius: f32,
    pub active: bool,
}

/// One pooled deterministic falling asteroid, including velocity and remaining HP.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Asteroid {
    pub velocity_x: f32,
    pub velocity_y: f32,
    pub radius: f32,
    pub hp: u8,
    pub active: bool,
}

/// Pooled visual marker for a screen-clearing pulse bomb.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Pulse {
    pub remaining_ticks: u8,
    pub active: bool,
}

const fn empty_bullet_pool() -> [StableId; MAX_BULLETS] {
    [StableId(0); MAX_BULLETS]
}

const fn empty_asteroid_pool() -> [StableId; MAX_ASTEROIDS] {
    [StableId(0); MAX_ASTEROIDS]
}

/// All run-wide state lives on the entity named `director`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameDirector {
    pub initialized: bool,
    pub game_over: bool,
    pub score: u32,
    pub hp: u8,
    pub fire_countdown: u16,
    pub spawn_countdown: u16,
    pub pulse_cooldown: u16,
    pub pulse_requested: bool,
    pub restart_requested: bool,
    pub elapsed_ticks: u64,
    pub initial_rng_state: [u64; 4],
    pub displayed_score: u32,
    pub displayed_hp: u8,
    pub displayed_game_over: bool,
    /// Derived caches, not run state: even an initialized director needs these
    /// rebuilt from live components after deserialization. IDs are ascending.
    #[serde(skip, default = "empty_bullet_pool")]
    pub bullet_pool: [StableId; MAX_BULLETS],
    #[serde(skip)]
    pub bullet_pool_len: usize,
    /// Pre-allocated asteroid entities in ascending [`StableId`] order.
    #[serde(skip, default = "empty_asteroid_pool")]
    pub asteroid_pool: [StableId; MAX_ASTEROIDS],
    #[serde(skip)]
    pub asteroid_pool_len: usize,
    /// Single reusable pulse ring entity.
    #[serde(skip)]
    pub pulse_id: Option<StableId>,
}

impl GameDirector {
    pub fn new(initial_rng_state: [u64; 4]) -> Self {
        Self {
            initialized: true,
            game_over: false,
            score: 0,
            hp: 5,
            fire_countdown: 0,
            spawn_countdown: 45,
            pulse_cooldown: 0,
            pulse_requested: false,
            restart_requested: false,
            elapsed_ticks: 0,
            initial_rng_state,
            // Force the first HUD presentation pass to write the strings.
            displayed_score: u32::MAX,
            displayed_hp: u8::MAX,
            displayed_game_over: true,
            bullet_pool: [StableId(0); MAX_BULLETS],
            bullet_pool_len: 0,
            asteroid_pool: [StableId(0); MAX_ASTEROIDS],
            asteroid_pool_len: 0,
            pulse_id: None,
        }
    }
}
