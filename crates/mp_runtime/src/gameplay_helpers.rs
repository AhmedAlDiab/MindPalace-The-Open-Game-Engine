//! Zero-allocation gameplay helpers: [`PathFollower`] and [`CooldownTimer`].

/// Fixed-capacity waypoint follower with deterministic linear travel and remainder carryover.
#[derive(Clone, Copy, Debug)]
pub struct PathFollower<const N: usize> {
    waypoints: [[f32; 2]; N],
    len: usize,
    cursor: usize,
    speed: f32,
    arrival_epsilon: f32,
    looping: bool,
    finished: bool,
}

impl<const N: usize> PathFollower<N> {
    /// Create an empty follower moving at `speed` units per second.
    pub fn new(speed: f32) -> Self {
        Self {
            waypoints: [[0.0; 2]; N],
            len: 0,
            cursor: 0,
            speed: if speed.is_finite() && speed > 0.0 {
                speed
            } else {
                0.0
            },
            arrival_epsilon: 1e-4,
            looping: false,
            finished: false,
        }
    }

    /// Return a copy configured with a finite non-negative arrival epsilon.
    pub fn with_arrival_epsilon(mut self, epsilon: f32) -> Self {
        if epsilon.is_finite() && epsilon >= 0.0 {
            self.arrival_epsilon = epsilon;
        }
        self
    }

    /// Return a copy configured to loop back to waypoint `0` after the last waypoint.
    pub fn with_looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// Append a finite waypoint. Returns `false` if full or non-finite.
    pub fn push(&mut self, point: [f32; 2]) -> bool {
        if self.len >= N || !point[0].is_finite() || !point[1].is_finite() {
            return false;
        }
        self.waypoints[self.len] = point;
        self.len += 1;
        self.finished = false;
        true
    }

    /// Remove all waypoints and reset traversal state.
    pub fn clear(&mut self) {
        self.len = 0;
        self.cursor = 0;
        self.finished = false;
    }

    /// Restart traversal at waypoint `0` while keeping existing waypoints.
    pub fn reset(&mut self) {
        self.cursor = 0;
        self.finished = false;
    }

    /// Number of stored waypoints.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when no waypoints are stored.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Index of the current target waypoint.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Return `true` when a non-looping path has reached its final waypoint.
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Advance `pos` toward the active waypoint by `speed * dt`, carrying leftover
    /// distance across reached segments. Returns `(next_pos, arrived_this_step)`.
    pub fn step(&mut self, mut pos: [f32; 2], dt: f32) -> ([f32; 2], bool) {
        if self.len == 0
            || self.finished
            || !pos[0].is_finite()
            || !pos[1].is_finite()
            || !dt.is_finite()
            || dt <= 0.0
            || self.speed <= 0.0
        {
            return (pos, false);
        }
        let mut remaining = self.speed * dt;
        if !remaining.is_finite() || remaining <= 0.0 {
            return (pos, false);
        }
        let mut arrived = false;
        // Guard against pathological zero-length looping waypoints.
        let mut hops = 0usize;
        let max_hops = self.len.saturating_mul(2).max(1);
        while remaining > 0.0 && !self.finished && hops < max_hops {
            let target = self.waypoints[self.cursor];
            let dx = target[0] - pos[0];
            let dy = target[1] - pos[1];
            let dist = (dx * dx + dy * dy).sqrt();
            if !dist.is_finite() {
                break;
            }
            if dist <= self.arrival_epsilon {
                pos = target;
                arrived = true;
                self.advance_cursor();
                hops += 1;
                continue;
            }
            if remaining >= dist {
                pos = target;
                remaining -= dist;
                arrived = true;
                self.advance_cursor();
                hops += 1;
            } else {
                let t = remaining / dist;
                pos = [pos[0] + dx * t, pos[1] + dy * t];
                break;
            }
        }
        (pos, arrived)
    }

    fn advance_cursor(&mut self) {
        if self.cursor + 1 < self.len {
            self.cursor += 1;
        } else if self.looping {
            self.cursor = 0;
        } else {
            self.finished = true;
        }
    }
}

/// Tick-locked deterministic cooldown timer (`0` heap allocations, no wall clock).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CooldownTimer {
    remaining_ticks: u32,
    duration_ticks: u32,
}

impl CooldownTimer {
    /// Create a cooldown timer starting at full `duration_ticks` remaining.
    pub const fn new(duration_ticks: u32) -> Self {
        Self {
            remaining_ticks: duration_ticks,
            duration_ticks,
        }
    }

    /// Create a cooldown timer that starts immediately ready (`remaining_ticks == 0`).
    pub const fn ready(duration_ticks: u32) -> Self {
        Self {
            remaining_ticks: 0,
            duration_ticks,
        }
    }

    /// Start the cooldown if ready. Returns `true` when triggered, `false` if still cooling down.
    pub fn trigger(&mut self) -> bool {
        if !self.is_ready() {
            return false;
        }
        self.remaining_ticks = self.duration_ticks;
        true
    }

    /// Advance the timer by one fixed simulation tick. Returns `true` on the tick it expires.
    pub fn tick(&mut self) -> bool {
        if self.remaining_ticks == 0 {
            return false;
        }
        self.remaining_ticks -= 1;
        self.remaining_ticks == 0
    }

    /// Return `true` when the timer has expired and can be triggered again.
    pub const fn is_ready(&self) -> bool {
        self.remaining_ticks == 0
    }

    /// Remaining cooldown ticks.
    pub const fn remaining_ticks(&self) -> u32 {
        self.remaining_ticks
    }

    /// Configured full cooldown duration in ticks.
    pub const fn duration_ticks(&self) -> u32 {
        self.duration_ticks
    }

    /// Fraction of the cooldown still remaining in `0.0..=1.0`.
    pub fn fraction_remaining(&self) -> f32 {
        if self.duration_ticks == 0 {
            return 0.0;
        }
        (self.remaining_ticks as f32 / self.duration_ticks as f32).clamp(0.0, 1.0)
    }

    /// Reset the timer back to ready (`remaining_ticks == 0`).
    pub fn reset(&mut self) {
        self.remaining_ticks = 0;
    }
}

#[cfg(test)]
#[path = "gameplay_helpers_tests.rs"]
mod tests;
