//! Zero-allocation platformer helpers: [`MovingPlatform`] and [`PlatformerFeel`].

/// Deterministic ping-pong segment mover with optional endpoint pause ticks.
#[derive(Clone, Copy, Debug)]
pub struct MovingPlatform {
    /// Starting world/canvas position.
    pub start: [f32; 2],
    /// Ending world/canvas position.
    pub end: [f32; 2],
    /// Travel speed in units per second.
    pub speed: f32,
    /// Fixed simulation ticks to pause at each endpoint.
    pub pause_ticks: u16,
    /// Normalized position along `[start, end]` in `0.0..=1.0`.
    pub progress: f32,
    /// Current travel direction (`1` toward `end`, `-1` toward `start`).
    pub dir: i8,
    /// Remaining endpoint pause ticks.
    pub pause_remaining: u16,
}

impl MovingPlatform {
    /// Create a new ping-pong moving platform starting at `start` moving toward `end`.
    pub fn new(start: [f32; 2], end: [f32; 2], speed: f32, pause_ticks: u16) -> Self {
        Self {
            start: if start[0].is_finite() && start[1].is_finite() {
                start
            } else {
                [0.0, 0.0]
            },
            end: if end[0].is_finite() && end[1].is_finite() {
                end
            } else {
                [0.0, 0.0]
            },
            speed: if speed.is_finite() && speed > 0.0 {
                speed
            } else {
                0.0
            },
            pause_ticks,
            progress: 0.0,
            dir: 1,
            pause_remaining: 0,
        }
    }

    /// Current interpolated position along `[start, end]`.
    pub fn current_pos(&self) -> [f32; 2] {
        let t = self.progress.clamp(0.0, 1.0);
        [
            self.start[0] + (self.end[0] - self.start[0]) * t,
            self.start[1] + (self.end[1] - self.start[1]) * t,
        ]
    }

    /// Advance the platform by `dt` seconds and return its exact per-tick displacement delta.
    pub fn step(&mut self, dt: f32) -> [f32; 2] {
        if !dt.is_finite() || dt <= 0.0 || self.speed <= 0.0 {
            return [0.0, 0.0];
        }
        if self.pause_remaining > 0 {
            self.pause_remaining -= 1;
            return [0.0, 0.0];
        }
        let dx = self.end[0] - self.start[0];
        let dy = self.end[1] - self.start[1];
        let dist = (dx * dx + dy * dy).sqrt();
        if !dist.is_finite() || dist <= 1e-6 {
            return [0.0, 0.0];
        }
        let prev = self.current_pos();
        let step_t = (self.speed * dt) / dist;
        let signed = if self.dir >= 0 { step_t } else { -step_t };
        let mut next_t = self.progress + signed;
        if next_t >= 1.0 {
            next_t = 1.0;
            self.dir = -1;
            self.pause_remaining = self.pause_ticks;
        } else if next_t <= 0.0 {
            next_t = 0.0;
            self.dir = 1;
            self.pause_remaining = self.pause_ticks;
        }
        self.progress = next_t;
        let next = self.current_pos();
        [next[0] - prev[0], next[1] - prev[1]]
    }

    /// Compute the carried position of a rider standing on top of the platform (canvas Y-down).
    ///
    /// Returns `Some(rider_pos + plat_delta)` when horizontally overlapping and the rider's
    /// bottom edge (`rider_pos[1] + rider_half[1]`) rests within `eps` of the platform's
    /// top edge (`plat_pos[1] - plat_half[1]`).
    pub fn carry_rider(
        rider_pos: [f32; 2],
        rider_half: [f32; 2],
        plat_pos: [f32; 2],
        plat_half: [f32; 2],
        plat_delta: [f32; 2],
        eps: f32,
    ) -> Option<[f32; 2]> {
        if !eps.is_finite() || eps < 0.0 {
            return None;
        }
        let horiz_overlap = rider_pos[0] + rider_half[0] > plat_pos[0] - plat_half[0]
            && rider_pos[0] - rider_half[0] < plat_pos[0] + plat_half[0];
        if !horiz_overlap {
            return None;
        }
        let rider_bottom = rider_pos[1] + rider_half[1];
        let plat_top = plat_pos[1] - plat_half[1];
        if (rider_bottom - plat_top).abs() <= eps {
            Some([rider_pos[0] + plat_delta[0], rider_pos[1] + plat_delta[1]])
        } else {
            None
        }
    }
}

/// Tick-locked coyote time, jump buffering, and variable-height jump cut helper.
#[derive(Clone, Copy, Debug)]
pub struct PlatformerFeel {
    /// Maximum ticks after leaving a ledge during which a jump is still allowed.
    pub coyote_ticks: u16,
    /// Remaining coyote-time ticks.
    pub coyote_remaining: u16,
    /// Maximum ticks a pressed jump stays buffered before landing.
    pub buffer_ticks: u16,
    /// Remaining jump-buffer ticks.
    pub buffer_remaining: u16,
    /// Velocity multiplier applied when jump is released early while ascending.
    pub jump_cut_scale: f32,
}

impl PlatformerFeel {
    /// Create a new platformer-feel helper with explicit tick windows and jump-cut multiplier.
    pub fn new(coyote_ticks: u16, buffer_ticks: u16, jump_cut_scale: f32) -> Self {
        Self {
            coyote_ticks,
            coyote_remaining: 0,
            buffer_ticks,
            buffer_remaining: 0,
            jump_cut_scale: if jump_cut_scale.is_finite() {
                jump_cut_scale.clamp(0.0, 1.0)
            } else {
                0.5
            },
        }
    }

    /// Update coyote and buffer timers for one tick.
    ///
    /// Returns `true` when a jump should fire, consuming both coyote and buffer windows.
    pub fn update(&mut self, grounded: bool, jump_just_pressed: bool) -> bool {
        if grounded {
            self.coyote_remaining = self.coyote_ticks;
        } else {
            self.coyote_remaining = self.coyote_remaining.saturating_sub(1);
        }
        if jump_just_pressed {
            self.buffer_remaining = self.buffer_ticks;
        } else {
            self.buffer_remaining = self.buffer_remaining.saturating_sub(1);
        }
        if self.coyote_remaining > 0 && self.buffer_remaining > 0 {
            self.coyote_remaining = 0;
            self.buffer_remaining = 0;
            true
        } else {
            false
        }
    }

    /// Scale ascending vertical velocity (`vy < 0.0` in canvas Y-down) when jump is released early.
    pub fn apply_jump_cut(&self, vy: f32, jump_held: bool) -> f32 {
        if !vy.is_finite() {
            return 0.0;
        }
        if !jump_held && vy < 0.0 {
            vy * self.jump_cut_scale
        } else {
            vy
        }
    }
}

#[cfg(test)]
#[path = "platformer_tests.rs"]
mod tests;
