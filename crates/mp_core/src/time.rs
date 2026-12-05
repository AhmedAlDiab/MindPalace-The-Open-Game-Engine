//! Fixed-timestep accumulator with a spiral-of-death guard.

/// Simulation step. All gameplay systems run at exactly 60 Hz.
pub const FIXED_TIMESTEP_SECS: f64 = 1.0 / 60.0;

/// Maximum number of simulation steps a single frame may catch up on.
pub const MAX_ACCUMULATED_FRAMES: u32 = 4;

/// Converts variable wall-clock deltas into a deterministic tick count.
#[derive(Clone, Debug, Default)]
pub struct FixedClock {
    accumulator: f64,
    tick: u64,
    time_seconds: f64,
}

impl FixedClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed the elapsed wall-clock seconds and return how many fixed steps
    /// should run this frame. Large deltas are clamped so a stall cannot cause
    /// an unbounded catch-up loop.
    pub fn advance(&mut self, delta_seconds: f64) -> u32 {
        let max_delta = FIXED_TIMESTEP_SECS * MAX_ACCUMULATED_FRAMES as f64;
        let delta = if delta_seconds.is_finite() {
            delta_seconds.clamp(0.0, max_delta)
        } else {
            0.0
        };

        self.accumulator += delta;
        let mut steps = 0;
        while self.accumulator >= FIXED_TIMESTEP_SECS && steps < MAX_ACCUMULATED_FRAMES {
            self.accumulator -= FIXED_TIMESTEP_SECS;
            self.tick += 1;
            self.time_seconds += FIXED_TIMESTEP_SECS;
            steps += 1;
        }
        steps
    }

    /// Interpolation factor in `[0, 1)` for rendering between ticks.
    pub fn alpha(&self) -> f32 {
        (self.accumulator / FIXED_TIMESTEP_SECS) as f32
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn time_seconds(&self) -> f64 {
        self.time_seconds
    }

    pub fn reset(&mut self) {
        self.accumulator = 0.0;
        self.tick = 0;
        self.time_seconds = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_second_is_sixty_ticks() {
        let mut clock = FixedClock::new();
        let mut total = 0;
        for _ in 0..60 {
            total += clock.advance(FIXED_TIMESTEP_SECS);
        }
        assert_eq!(total, 60);
        assert_eq!(clock.tick(), 60);
    }

    #[test]
    fn long_stall_is_clamped() {
        let mut clock = FixedClock::new();
        let steps = clock.advance(10.0);
        assert_eq!(steps, MAX_ACCUMULATED_FRAMES);
    }

    #[test]
    fn alpha_tracks_remainder() {
        let mut clock = FixedClock::new();
        clock.advance(FIXED_TIMESTEP_SECS * 1.5);
        assert_eq!(clock.tick(), 1);
        assert!((clock.alpha() - 0.5).abs() < 1e-5);
    }
}
