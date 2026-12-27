//! Deterministic, zero-allocation FSRS-6 spaced-repetition scheduler (21 weights).
//!
//! Uses `libm::{powf, expf}` so scheduling matches across Android `arm64-v8a`,
//! Linux `x86_64`, and Windows. All inputs and intermediate values are clamped
//! so `NaN`, `Inf`, negative elapsed time, or extreme weights never produce
//! non-finite outputs or divide by zero.

use libm::{expf, powf};
use serde::{Deserialize, Serialize};

const SECS_PER_DAY: f64 = 86_400.0;
const MIN_STABILITY: f32 = 0.01;
const MAX_STABILITY: f32 = 36_500.0;
const MIN_DIFFICULTY: f32 = 1.0;
const MAX_DIFFICULTY: f32 = 10.0;
const MIN_DECAY: f32 = 0.05;
const MAX_DECAY: f32 = 0.8;
const DEFAULT_RETENTION: f32 = 0.9;

/// Standard FSRS-6 21 default parameters (`w[17..=19]` same-day, `w[20]` decay).
pub const FSRS6_DEFAULT_WEIGHTS: [f32; 21] = [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
];

/// Review grade (1..=4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Rating {
    /// Again variant.
    Again = 1,
    /// Hard variant.
    Hard = 2,
    /// Good variant.
    Good = 3,
    /// Easy variant.
    Easy = 4,
}

impl Rating {
    /// Borrow as f32.
    pub const fn as_f32(self) -> f32 {
        self as u8 as f32
    }
}

/// Serializable card state for `VersionedSave<FsrsCard>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FsrsCard {
    /// Stability.
    pub stability: f32,
    /// Difficulty.
    pub difficulty: f32,
    /// Last review in seconds.
    pub last_review_secs: i64,
    /// Reps.
    pub reps: u32,
    /// Lapses.
    pub lapses: u32,
}

/// Result of scheduling one review at `now_secs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FsrsOutcome {
    /// Card.
    pub card: FsrsCard,
    /// Next due in seconds.
    pub next_due_secs: i64,
    /// Interval days.
    pub interval_days: f32,
    /// Retrievability.
    pub retrievability: f32,
}

/// Zero-allocation FSRS-6 scheduler.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fsrs6 {
    w: [f32; 21],
    desired_retention: f32,
}

impl Default for Fsrs6 {
    fn default() -> Self {
        Self::with_defaults()
    }
}

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn clamp_s(s: f32) -> f32 {
    finite_or(s, MIN_STABILITY).clamp(MIN_STABILITY, MAX_STABILITY)
}

fn clamp_d(d: f32) -> f32 {
    finite_or(d, 5.0).clamp(MIN_DIFFICULTY, MAX_DIFFICULTY)
}

impl Fsrs6 {
    /// Return a copy configured with defaults.
    pub const fn with_defaults() -> Self {
        Self {
            w: FSRS6_DEFAULT_WEIGHTS,
            desired_retention: DEFAULT_RETENTION,
        }
    }

    /// Build a scheduler from custom 21 weights (sanitizing non-finite values and `w[20]` decay).
    pub fn with_weights(mut weights: [f32; 21], desired_retention: f32) -> Self {
        for (i, slot) in weights.iter_mut().enumerate() {
            *slot = finite_or(*slot, FSRS6_DEFAULT_WEIGHTS[i]).clamp(-20.0, 40.0);
        }
        weights[20] = weights[20].clamp(MIN_DECAY, MAX_DECAY);
        let retention = finite_or(desired_retention, DEFAULT_RETENTION).clamp(0.7, 0.99);
        Self {
            w: weights,
            desired_retention: retention,
        }
    }

    fn decay(&self) -> f32 {
        finite_or(self.w[20], FSRS6_DEFAULT_WEIGHTS[20]).clamp(MIN_DECAY, MAX_DECAY)
    }

    fn factor(&self) -> f32 {
        let dec = self.decay();
        powf(0.9, -1.0 / dec) - 1.0
    }

    /// Power-law forgetting curve retrievability in `(0.0, 1.0]`.
    pub fn retrievability(&self, stability: f32, elapsed_days: f32) -> f32 {
        let s = clamp_s(stability);
        let t = finite_or(elapsed_days, 0.0).max(0.0);
        let dec = self.decay();
        let f = self.factor().max(1e-6);
        let r = powf(1.0 + f * (t / s), -dec);
        finite_or(r, 1.0).clamp(0.0, 1.0)
    }

    fn next_interval_days(&self, stability: f32) -> f32 {
        let s = clamp_s(stability);
        let dec = self.decay();
        let f = self.factor().max(1e-6);
        let raw = (s / f) * (powf(self.desired_retention, -1.0 / dec) - 1.0);
        finite_or(raw, 1.0).clamp(MIN_STABILITY, MAX_STABILITY)
    }

    /// Schedule the next review using UTC Unix seconds (matching `GameApp::utc_timestamp_secs`).
    pub fn review(&self, card: FsrsCard, rating: Rating, now_secs: i64) -> FsrsOutcome {
        let w = &self.w;
        let g = rating.as_f32();
        let is_new = card.reps == 0 || !card.stability.is_finite() || card.stability <= 0.0;

        let (stability, difficulty, r_now, lapses) = if is_new {
            let s0 = clamp_s(w[(rating as usize) - 1]);
            let d0 = clamp_d(w[4] - expf(w[5] * (g - 1.0)) + 1.0);
            let lapses = if rating == Rating::Again {
                card.lapses.saturating_add(1)
            } else {
                card.lapses
            };
            (s0, d0, 1.0, lapses)
        } else {
            let elapsed_secs = now_secs.saturating_sub(card.last_review_secs).max(0) as f64;
            let elapsed_days = (elapsed_secs / SECS_PER_DAY) as f32;
            let old_s = clamp_s(card.stability);
            let old_d = clamp_d(card.difficulty);
            let r = self.retrievability(old_s, elapsed_days);

            let d_init_easy = clamp_d(w[4] - expf(w[5] * 3.0) + 1.0);
            let delta_d = -w[6] * (g - 3.0);
            let d_prime = old_d + delta_d * ((10.0 - old_d) / 9.0);
            let new_d = clamp_d(w[7] * d_init_easy + (1.0 - w[7]) * d_prime);

            let new_s = if elapsed_days < 1.0 {
                // FSRS-6 same-day short-term stability update using w[17..=19].
                let mult = expf(w[17] * (g - 3.0 + w[18])) * powf(old_s, -w[19].clamp(0.0, 1.0));
                let safe_mult = if g >= 3.0 { mult.max(1.0) } else { mult };
                clamp_s(old_s * finite_or(safe_mult, 1.0))
            } else if rating == Rating::Again {
                let s_fail = w[11]
                    * powf(old_d, -w[12].clamp(0.0, 2.0))
                    * (powf(old_s + 1.0, w[13].clamp(0.0, 2.0)) - 1.0)
                    * expf(w[14] * (1.0 - r));
                clamp_s(finite_or(s_fail, MIN_STABILITY).min(old_s))
            } else {
                let hard_penalty = if rating == Rating::Hard { w[15] } else { 1.0 };
                let easy_bonus = if rating == Rating::Easy { w[16] } else { 1.0 };
                let gain = expf(w[8])
                    * (11.0 - old_d)
                    * powf(old_s, -w[9].clamp(0.0, 2.0))
                    * (expf(w[10] * (1.0 - r)) - 1.0)
                    * hard_penalty
                    * easy_bonus;
                clamp_s(old_s * (1.0 + finite_or(gain, 0.0).max(0.0)))
            };
            let lapses = if rating == Rating::Again {
                card.lapses.saturating_add(1)
            } else {
                card.lapses
            };
            (new_s, new_d, r, lapses)
        };

        let interval_days = if rating == Rating::Again {
            (self.next_interval_days(stability)).min(1.0)
        } else {
            self.next_interval_days(stability)
        };
        let next_due_secs = now_secs.saturating_add((interval_days as f64 * SECS_PER_DAY) as i64);
        FsrsOutcome {
            card: FsrsCard {
                stability,
                difficulty,
                last_review_secs: now_secs,
                reps: card.reps.saturating_add(1),
                lapses,
            },
            next_due_secs,
            interval_days,
            retrievability: r_now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_runtime::save::VersionedSave;

    #[test]
    fn rating_ordering_and_determinism_hold() {
        let sched = Fsrs6::with_defaults();
        let now = 1_767_225_600i64;
        let a = sched.review(FsrsCard::default(), Rating::Again, now);
        let h = sched.review(FsrsCard::default(), Rating::Hard, now);
        let g = sched.review(FsrsCard::default(), Rating::Good, now);
        let e = sched.review(FsrsCard::default(), Rating::Easy, now);
        assert!(a.interval_days < h.interval_days);
        assert!(h.interval_days < g.interval_days);
        assert!(g.interval_days < e.interval_days);
        assert_eq!(g, sched.review(FsrsCard::default(), Rating::Good, now));

        // Same-day review uses w[17..=19] and stays finite.
        let same_day = sched.review(g.card, Rating::Good, now + 3_600);
        assert!(same_day.card.stability.is_finite());
        assert!(same_day.interval_days.is_finite());
    }

    #[test]
    fn nan_extreme_weights_and_negative_elapsed_never_poison() {
        let mut bad_w = [f32::NAN; 21];
        bad_w[20] = -100.0;
        let sched = Fsrs6::with_weights(bad_w, f32::INFINITY);
        let bad_card = FsrsCard {
            stability: f32::NAN,
            difficulty: f32::INFINITY,
            last_review_secs: 10_000,
            reps: 3,
            lapses: 0,
        };
        let out = sched.review(bad_card, Rating::Good, 500);
        assert!(out.card.stability.is_finite() && out.card.stability > 0.0);
        assert!(out.card.difficulty.is_finite() && out.card.difficulty >= 1.0);
        assert!(out.interval_days.is_finite() && out.interval_days > 0.0);
        assert!(out.retrievability.is_finite());

        let bytes = VersionedSave::new(1, out.card).to_bytes().unwrap();
        let restored: FsrsCard = VersionedSave::from_bytes_expecting(&bytes, 1).unwrap();
        assert_eq!(restored, out.card);
    }
}
