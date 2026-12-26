//! Opt-in multi-touch `Pinch` and `TwoFingerTap` recognition (`R26`).
//!
//! Invoked only when [`GestureConfig::multi_touch`] is `true`. Performs zero
//! heap allocations and uses portable arithmetic only (no `libm` dependency).

use crate::{GestureConfig, GestureEvent, GestureKind};

/// Minimum initial pointer separation (pixels) before a pinch ratio locks in.
const MIN_PINCH_SPAN: f32 = 1e-3;
/// Minimum per-step ratio change required to emit a [`GestureKind::Pinch`].
const MIN_PINCH_DELTA: f32 = 1e-3;

#[derive(Clone, Copy, Debug, Default)]
struct TrackedPair {
    id_a: u32,
    id_b: u32,
    start_a: [f32; 2],
    start_b: [f32; 2],
    pos_a: [f32; 2],
    pos_b: [f32; 2],
    down_tick_a: u64,
    down_tick_b: u64,
    active: bool,
}

/// Fixed-size, `Copy` state machine for two-finger pinch and two-finger tap.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct MultiTouchState {
    pinch: TrackedPair,
    initial_span: f32,
    last_scale: f32,
    tap: TrackedPair,
    tap_lifted_a: bool,
    tap_lifted_b: bool,
    tap_disarmed: bool,
}

impl MultiTouchState {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn on_down(
        &mut self,
        tick: u64,
        pointer_id: u32,
        pos: [f32; 2],
        active_count: usize,
        other: Option<(u32, [f32; 2], u64, bool)>,
    ) {
        if active_count >= 3 {
            // A third concurrent touch disarms two-finger tap.
            self.tap.active = false;
            self.tap_disarmed = true;
            return;
        }
        if active_count == 2
            && let Some((other_id, other_pos, other_down, other_dragged)) = other
            && other_id != pointer_id
        {
            self.pinch = TrackedPair {
                id_a: other_id,
                id_b: pointer_id,
                start_a: other_pos,
                start_b: pos,
                pos_a: other_pos,
                pos_b: pos,
                down_tick_a: other_down,
                down_tick_b: tick,
                active: true,
            };
            let span = distance(other_pos, pos);
            self.initial_span = if span.is_finite() && span > MIN_PINCH_SPAN {
                span
            } else {
                0.0
            };
            self.last_scale = 1.0;

            if !other_dragged && !self.tap_disarmed {
                self.tap = self.pinch;
                self.tap_lifted_a = false;
                self.tap_lifted_b = false;
            }
        }
    }

    pub(super) fn on_move(
        &mut self,
        config: &GestureConfig,
        pointer_id: u32,
        pos: [f32; 2],
    ) -> Option<GestureEvent> {
        // Update two-finger tap tracking.
        if self.tap.active {
            if pointer_id == self.tap.id_a && !self.tap_lifted_a {
                self.tap.pos_a = pos;
                if dist_sq(self.tap.start_a, pos)
                    > config.tap_max_distance * config.tap_max_distance
                {
                    self.tap.active = false;
                    self.tap_disarmed = true;
                }
            } else if pointer_id == self.tap.id_b && !self.tap_lifted_b {
                self.tap.pos_b = pos;
                if dist_sq(self.tap.start_b, pos)
                    > config.tap_max_distance * config.tap_max_distance
                {
                    self.tap.active = false;
                    self.tap_disarmed = true;
                }
            }
        }

        // Update pinch tracking.
        if !self.pinch.active {
            return None;
        }
        if pointer_id == self.pinch.id_a {
            self.pinch.pos_a = pos;
        } else if pointer_id == self.pinch.id_b {
            self.pinch.pos_b = pos;
        } else {
            return None;
        }
        let span = distance(self.pinch.pos_a, self.pinch.pos_b);
        if !span.is_finite() || span <= MIN_PINCH_SPAN {
            return None;
        }
        if self.initial_span <= MIN_PINCH_SPAN {
            // Coincident start: wait until pointers separate before locking span.
            self.initial_span = span;
            self.last_scale = 1.0;
            return None;
        }
        let scale = span / self.initial_span;
        let delta = scale - self.last_scale;
        if !scale.is_finite() || !delta.is_finite() || delta.abs() < MIN_PINCH_DELTA {
            return None;
        }
        self.last_scale = scale;
        let center = midpoint(self.pinch.pos_a, self.pinch.pos_b);
        Some(GestureEvent {
            pointer_id: self.pinch.id_a,
            kind: GestureKind::Pinch {
                center,
                scale,
                delta,
            },
            start: midpoint(self.pinch.start_a, self.pinch.start_b),
            end: center,
        })
    }

    pub(super) fn on_up(
        &mut self,
        config: &GestureConfig,
        tick: u64,
        pointer_id: u32,
        pos: [f32; 2],
        cancelled: bool,
        remaining_active: usize,
    ) -> Option<GestureEvent> {
        let mut emitted = None;
        if self.pinch.active && (pointer_id == self.pinch.id_a || pointer_id == self.pinch.id_b) {
            self.pinch.active = false;
            self.initial_span = 0.0;
            self.last_scale = 1.0;
        }
        if self.tap.active {
            if cancelled {
                self.tap.active = false;
                self.tap_disarmed = true;
            } else if pointer_id == self.tap.id_a || pointer_id == self.tap.id_b {
                let max_sq = config.tap_max_distance * config.tap_max_distance;
                let (start, lifted) = if pointer_id == self.tap.id_a {
                    self.tap.pos_a = pos;
                    self.tap_lifted_a = true;
                    (self.tap.start_a, true)
                } else {
                    self.tap.pos_b = pos;
                    self.tap_lifted_b = true;
                    (self.tap.start_b, true)
                };
                let down = if pointer_id == self.tap.id_a {
                    self.tap.down_tick_a
                } else {
                    self.tap.down_tick_b
                };
                if lifted
                    && (dist_sq(start, pos) > max_sq
                        || tick.saturating_sub(down) > config.tap_max_ticks)
                {
                    self.tap.active = false;
                    self.tap_disarmed = true;
                } else if self.tap_lifted_a && self.tap_lifted_b {
                    let center = midpoint(self.tap.pos_a, self.tap.pos_b);
                    let start_center = midpoint(self.tap.start_a, self.tap.start_b);
                    self.tap.active = false;
                    emitted = Some(GestureEvent {
                        pointer_id: self.tap.id_a,
                        kind: GestureKind::TwoFingerTap { center },
                        start: start_center,
                        end: center,
                    });
                }
            }
        }
        if remaining_active == 0 {
            self.tap_disarmed = false;
            self.tap_lifted_a = false;
            self.tap_lifted_b = false;
        }
        emitted
    }
}

#[inline]
fn dist_sq(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    dx * dx + dy * dy
}

#[inline]
fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    dist_sq(a, b).sqrt()
}

#[inline]
fn midpoint(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}
