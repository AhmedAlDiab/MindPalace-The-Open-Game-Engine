//! Fixed-tick game feel. Settings latch once at the next tick's entry.
use mp_core::FIXED_TIMESTEP_SECS;

#[derive(Clone, Debug)]
/// Time control.
pub struct TimeControl {
    scale: f32,
    hitstop_ticks: u32,
    world_dt: f32,
    world_ticks: f64,
    hitstop_active: bool,
}

impl Default for TimeControl {
    fn default() -> Self {
        Self {
            scale: 1.,
            hitstop_ticks: 0,
            world_dt: FIXED_TIMESTEP_SECS as f32,
            world_ticks: 0.,
            hitstop_active: false,
        }
    }
}

impl TimeControl {
    /// Set time scale.
    pub fn set_time_scale(&mut self, scale: f32) {
        if scale.is_finite() {
            self.scale = scale.clamp(0., 4.);
        }
    }
    /// Time scale.
    pub fn time_scale(&self) -> f32 {
        self.scale
    }
    /// Overlapping requests retain the longer remaining freeze.
    pub fn hitstop(&mut self, ticks: u32) {
        self.hitstop_ticks = self.hitstop_ticks.max(ticks);
    }
    /// Hitstop remaining.
    pub fn hitstop_remaining(&self) -> u32 {
        self.hitstop_ticks
    }
    /// World delta time.
    pub fn world_dt(&self) -> f32 {
        self.world_dt
    }
    /// Unscaled delta time.
    pub fn unscaled_dt(&self) -> f32 {
        FIXED_TIMESTEP_SECS as f32
    }
    /// World time seconds.
    pub fn world_time_seconds(&self) -> f64 {
        self.world_ticks * FIXED_TIMESTEP_SECS
    }
    pub(crate) fn world_ticks(&self) -> f64 {
        self.world_ticks
    }
    pub(crate) fn begin_tick(&mut self) {
        self.hitstop_active = self.hitstop_ticks > 0;
        let scale = if self.hitstop_ticks > 0 {
            self.hitstop_ticks -= 1;
            0.
        } else {
            self.scale
        };
        self.world_dt = (FIXED_TIMESTEP_SECS * f64::from(scale)) as f32;
        self.world_ticks += f64::from(scale);
    }
    pub(crate) fn buffering_touches(&self) -> bool {
        self.hitstop_active && self.scale > 0.
    }
}
