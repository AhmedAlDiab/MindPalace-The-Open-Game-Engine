//! Zero-allocation scalar tween primitives and fixed-capacity tagged tween pool.
//!
//! Unlike [`crate::tween::TweenPool`] (which drives ECS entity components by
//! [`mp_core::StableId`]), this pool stores standalone `f32` tweens keyed by a
//! caller-chosen `u32` tag with zero heap allocations.

use mp_core::Easing;

/// How a [`Tween`] behaves once `elapsed` reaches `duration`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TweenLoop {
    /// Stop at `to` and mark [`Tween::finished`] as `true`.
    #[default]
    Once,
    /// Wrap back to `from` continuously.
    Loop,
    /// Alternate smoothly from `from` -> `to` -> `from`.
    PingPong,
}

/// Standalone finite-guarded scalar tween.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    /// Starting value.
    pub from: f32,
    /// Target value.
    pub to: f32,
    /// Duration in seconds (clamped to `>= 0.0` when sampling).
    pub duration: f32,
    /// Elapsed time in seconds.
    pub elapsed: f32,
    /// Easing curve applied to normalized progress.
    pub easing: Easing,
    /// Repeat behaviour when reaching `duration`.
    pub loop_mode: TweenLoop,
    /// `true` once a [`TweenLoop::Once`] tween reaches `duration`.
    pub finished: bool,
}

impl Tween {
    /// Construct a new tween starting at `elapsed = 0.0`.
    pub const fn new(
        from: f32,
        to: f32,
        duration: f32,
        easing: Easing,
        loop_mode: TweenLoop,
    ) -> Self {
        Self {
            from,
            to,
            duration,
            elapsed: 0.0,
            easing,
            loop_mode,
            finished: false,
        }
    }

    /// Sample the current value without mutating state.
    pub fn sample(&self) -> f32 {
        if !self.from.is_finite() || !self.to.is_finite() {
            return if self.from.is_finite() {
                self.from
            } else if self.to.is_finite() {
                self.to
            } else {
                0.0
            };
        }
        if !self.duration.is_finite() || self.duration <= 0.0 {
            return self.to;
        }
        if !self.elapsed.is_finite() || self.elapsed <= 0.0 {
            return self.from;
        }
        let raw_t = match self.loop_mode {
            TweenLoop::Once => {
                if self.finished || self.elapsed >= self.duration {
                    return self.to;
                }
                (self.elapsed / self.duration).clamp(0.0, 1.0)
            }
            TweenLoop::Loop => {
                let rem = self.elapsed.rem_euclid(self.duration);
                (rem / self.duration).clamp(0.0, 1.0)
            }
            TweenLoop::PingPong => {
                let period = self.duration * 2.0;
                if !period.is_finite() || period <= 0.0 {
                    return self.to;
                }
                let rem = self.elapsed.rem_euclid(period);
                if rem <= self.duration {
                    (rem / self.duration).clamp(0.0, 1.0)
                } else {
                    (1.0 - (rem - self.duration) / self.duration).clamp(0.0, 1.0)
                }
            }
        };
        let eased = self.easing.apply(raw_t);
        if !eased.is_finite() {
            return self.to;
        }
        self.from + (self.to - self.from) * eased
    }

    /// Advance the tween by `dt` seconds (ignoring non-finite or negative `dt`)
    /// and return the new sampled value.
    pub fn step(&mut self, dt: f32) -> f32 {
        if dt.is_finite() && dt > 0.0 && !self.finished {
            if !self.elapsed.is_finite() || self.elapsed < 0.0 {
                self.elapsed = 0.0;
            }
            self.elapsed += dt;
            if matches!(self.loop_mode, TweenLoop::Once)
                && (!self.duration.is_finite()
                    || self.duration <= 0.0
                    || self.elapsed >= self.duration)
            {
                self.elapsed = self.duration.max(0.0);
                self.finished = true;
            }
        }
        self.sample()
    }

    /// Reset elapsed time to `0.0` and clear [`Self::finished`].
    pub fn reset(&mut self) {
        self.elapsed = 0.0;
        self.finished = false;
    }
}

/// Fixed-capacity, zero-allocation tagged pool of scalar [`Tween`] instances.
#[derive(Clone, Copy, Debug)]
pub struct TweenPool<const N: usize> {
    slots: [Option<(u32, Tween)>; N],
}

impl<const N: usize> Default for TweenPool<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> TweenPool<N> {
    /// Create an empty pool with capacity `N`.
    pub const fn new() -> Self {
        Self { slots: [None; N] }
    }

    /// Start or replace a tween identified by `tag`.
    ///
    /// Returns `false` if the pool is full and `tag` is not already active.
    pub fn start(&mut self, tag: u32, tween: Tween) -> bool {
        if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| matches!(s, Some((t, _)) if *t == tag))
        {
            *slot = Some((tag, tween));
            return true;
        }
        if let Some(slot) = self.slots.iter_mut().find(|s| s.is_none()) {
            *slot = Some((tag, tween));
            return true;
        }
        false
    }

    /// Sample the current value for `tag`, or `None` if not present.
    pub fn value(&self, tag: u32) -> Option<f32> {
        self.slots.iter().find_map(|s| match s {
            Some((t, tween)) if *t == tag => Some(tween.sample()),
            _ => None,
        })
    }

    /// Advance every active tween in the pool by `dt` seconds.
    pub fn step_all(&mut self, dt: f32) {
        for (_, tween) in self.slots.iter_mut().flatten() {
            let _ = tween.step(dt);
        }
    }

    /// Cancel and remove the tween identified by `tag`.
    ///
    /// Returns `true` if a matching tween was removed.
    pub fn cancel(&mut self, tag: u32) -> bool {
        if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| matches!(s, Some((t, _)) if *t == tag))
        {
            *slot = None;
            return true;
        }
        false
    }

    /// Remove all tweens from the pool.
    pub fn clear(&mut self) {
        self.slots.fill(None);
    }

    /// Return the number of occupied slots in the pool.
    pub fn active_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }
}

#[cfg(test)]
#[path = "tween_pool_tests.rs"]
mod tests;
