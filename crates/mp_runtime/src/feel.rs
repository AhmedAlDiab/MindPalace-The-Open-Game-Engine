//! Zero-allocation game-feel and accessibility helpers.
//!
//! Provides deterministic, finite-guarded primitives for reduced-motion-aware
//! squash-and-stretch springs, tick-locked damage flashes, and decaying
//! knockback impulses.

/// Accessibility and tuning knobs for game-feel effects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameFeelConfig {
    /// Motion reduction factor in `[0.0, 1.0]` (`0.0` = full motion, `1.0` = static).
    pub reduced_motion: f32,
    /// Flash opacity multiplier in `[0.0, 1.0]` (`0.0` = disabled, `1.0` = full).
    pub flash_intensity: f32,
    /// Upper bound on hitstop freeze ticks requested through feel helpers.
    pub max_hitstop_ticks: u32,
}

impl Default for GameFeelConfig {
    fn default() -> Self {
        Self {
            reduced_motion: 0.0,
            flash_intensity: 1.0,
            max_hitstop_ticks: 12,
        }
    }
}

impl GameFeelConfig {
    /// Return a copy with `reduced_motion` and `flash_intensity` clamped to `[0.0, 1.0]`
    /// and non-finite floats replaced by safe defaults.
    pub fn clamped(self) -> Self {
        Self {
            reduced_motion: clamp01_or(self.reduced_motion, 0.0),
            flash_intensity: clamp01_or(self.flash_intensity, 1.0),
            max_hitstop_ticks: self.max_hitstop_ticks,
        }
    }
}

/// Volume-preserving squash-and-stretch spring (`scale_x * scale_y ≈ 1.0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SquashSpring {
    /// Current horizontal scale factor (resting at `1.0`).
    pub scale_x: f32,
    /// Current horizontal scale velocity.
    pub vel_x: f32,
    /// Hooke stiffness coefficient.
    pub stiffness: f32,
    /// Linear velocity damping coefficient.
    pub damping: f32,
}

impl Default for SquashSpring {
    fn default() -> Self {
        Self {
            scale_x: 1.0,
            vel_x: 0.0,
            stiffness: 180.0,
            damping: 14.0,
        }
    }
}

impl SquashSpring {
    /// Create a spring with custom `stiffness` and `damping` coefficients.
    pub fn new(stiffness: f32, damping: f32) -> Self {
        Self {
            scale_x: 1.0,
            vel_x: 0.0,
            stiffness: if stiffness.is_finite() {
                stiffness.max(0.0)
            } else {
                180.0
            },
            damping: if damping.is_finite() {
                damping.max(0.0)
            } else {
                14.0
            },
        }
    }

    /// Apply a horizontal scale impulse (positive stretches wide, negative squashes tall).
    pub fn trigger(&mut self, impulse: f32) {
        if impulse.is_finite() {
            self.vel_x += impulse;
        }
    }

    /// Advance the spring by `dt` seconds and return `[scale_x, scale_y]`.
    ///
    /// Preserves approximate area (`sx * sy ≈ 1.0`) and blends smoothly toward
    /// `[1.0, 1.0]` as `cfg.reduced_motion` approaches `1.0`.
    pub fn step(&mut self, dt: f32, cfg: &GameFeelConfig) -> [f32; 2] {
        let cfg = cfg.clamped();
        if dt.is_finite() && dt > 0.0 {
            let safe_dt = dt.min(0.1);
            let accel = (1.0 - self.scale_x) * self.stiffness - self.vel_x * self.damping;
            self.vel_x += accel * safe_dt;
            self.scale_x += self.vel_x * safe_dt;
            if !self.scale_x.is_finite() || !self.vel_x.is_finite() {
                self.scale_x = 1.0;
                self.vel_x = 0.0;
            }
            self.scale_x = self.scale_x.clamp(0.25, 4.0);
        }
        let raw_x = if self.scale_x.is_finite() {
            self.scale_x.clamp(0.25, 4.0)
        } else {
            1.0
        };
        let motion = 1.0 - cfg.reduced_motion;
        let sx = (1.0 + (raw_x - 1.0) * motion).clamp(0.25, 4.0);
        let sy = (1.0 / sx).clamp(0.25, 4.0);
        [sx, sy]
    }
}

/// Tick-locked damage/hit flash timer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitFlash {
    /// Remaining active ticks.
    pub remaining_ticks: u32,
    /// Total duration of the most recent flash trigger.
    pub duration_ticks: u32,
    /// Target RGBA flash color (`a` is peak opacity before `flash_intensity`).
    pub color: [f32; 4],
}

impl Default for HitFlash {
    fn default() -> Self {
        Self {
            remaining_ticks: 0,
            duration_ticks: 0,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

impl HitFlash {
    /// Trigger a flash for `ticks` fixed ticks with `color`.
    pub fn trigger(&mut self, ticks: u32, color: [f32; 4]) {
        if ticks == 0 {
            return;
        }
        self.remaining_ticks = self.remaining_ticks.max(ticks);
        self.duration_ticks = self.duration_ticks.max(ticks);
        self.color = [
            clamp01_or(color[0], 1.0),
            clamp01_or(color[1], 1.0),
            clamp01_or(color[2], 1.0),
            clamp01_or(color[3], 1.0),
        ];
    }

    /// Advance the flash countdown by one fixed tick.
    pub fn tick(&mut self) {
        self.remaining_ticks = self.remaining_ticks.saturating_sub(1);
        if self.remaining_ticks == 0 {
            self.duration_ticks = 0;
        }
    }

    /// Return the active `[r, g, b, a]` flash color scaled by `cfg.flash_intensity`.
    pub fn active_flash(&self, cfg: &GameFeelConfig) -> [f32; 4] {
        if self.remaining_ticks == 0 {
            return [0.0; 4];
        }
        let cfg = cfg.clamped();
        let falloff = if self.duration_ticks > 0 {
            self.remaining_ticks as f32 / self.duration_ticks as f32
        } else {
            1.0
        };
        let alpha = (self.color[3] * falloff * cfg.flash_intensity).clamp(0.0, 1.0);
        [self.color[0], self.color[1], self.color[2], alpha]
    }
}

/// Deterministic decaying knockback velocity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Knockback {
    /// Current knockback velocity `[vx, vy]`.
    pub velocity: [f32; 2],
}

impl Knockback {
    /// Apply a knockback velocity impulse scaled down by `cfg.reduced_motion`.
    pub fn apply(&mut self, vx: f32, vy: f32, cfg: &GameFeelConfig) {
        let cfg = cfg.clamped();
        let scale = 1.0 - cfg.reduced_motion;
        if vx.is_finite() {
            self.velocity[0] = vx * scale;
        }
        if vy.is_finite() {
            self.velocity[1] = vy * scale;
        }
    }

    /// Decay knockback velocity by `friction` over `dt` seconds and return the updated velocity.
    pub fn step(&mut self, dt: f32, friction: f32) -> [f32; 2] {
        if !dt.is_finite() || dt <= 0.0 || !friction.is_finite() || friction <= 0.0 {
            return self.velocity;
        }
        let decay = (1.0 - friction * dt).clamp(0.0, 1.0);
        self.velocity[0] *= decay;
        self.velocity[1] *= decay;
        if self.velocity[0].abs() < 1e-4 {
            self.velocity[0] = 0.0;
        }
        if self.velocity[1].abs() < 1e-4 {
            self.velocity[1] = 0.0;
        }
        self.velocity
    }
}

fn clamp01_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        fallback
    }
}

#[cfg(test)]
#[path = "feel_tests.rs"]
mod feel_tests;
