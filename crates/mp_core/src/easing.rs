//! Deterministic easing curves for tweens and transitions.
//!
//! Every curve maps `0.0` to `0.0` and `1.0` to `1.0`. `apply` clamps its
//! *input* `t` to `[0.0, 1.0]` so out-of-range frames stay bounded; note that
//! [`Easing::EaseOutBack`] intentionally overshoots its *output* past `1.0`
//! before settling back to `1.0`.

/// One easing curve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Easing {
    #[default]
    /// Linear variant.
    Linear,
    /// Ease in quad variant.
    EaseInQuad,
    /// Ease out quad variant.
    EaseOutQuad,
    /// Ease in out quad variant.
    EaseInOutQuad,
    /// Ease out cubic variant.
    EaseOutCubic,
    /// Overshoots past `1.0` near the end, then settles.
    EaseOutBack,
}

impl Easing {
    /// Apply the curve with `t` clamped to `0..=1`.
    pub fn apply(self, t: f32) -> f32 {
        self.apply_unclamped(t.clamp(0.0, 1.0))
    }

    /// Apply the curve without clamping; callers that need overshoot use this.
    pub fn apply_unclamped(self, t: f32) -> f32 {
        match self {
            Self::Linear => t,
            Self::EaseInQuad => t * t,
            Self::EaseOutQuad => t * (2.0 - t),
            Self::EaseInOutQuad => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    -1.0 + (4.0 - 2.0 * t) * t
                }
            }
            Self::EaseOutCubic => {
                let inverted = t - 1.0;
                inverted * inverted * inverted + 1.0
            }
            Self::EaseOutBack => {
                const C1: f32 = 1.701_58;
                let shifted = t - 1.0;
                1.0 + (C1 + 1.0) * shifted * shifted * shifted + C1 * shifted * shifted
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Easing; 6] = [
        Easing::Linear,
        Easing::EaseInQuad,
        Easing::EaseOutQuad,
        Easing::EaseInOutQuad,
        Easing::EaseOutCubic,
        Easing::EaseOutBack,
    ];

    #[test]
    fn endpoints_are_exact() {
        for curve in ALL {
            assert!((curve.apply(0.0)).abs() < 1e-6, "{curve:?} at 0");
            assert!((curve.apply(1.0) - 1.0).abs() < 1e-6, "{curve:?} at 1");
        }
    }

    #[test]
    fn input_is_clamped() {
        for curve in ALL {
            assert!((curve.apply(-1.0)).abs() < 1e-6, "{curve:?} below 0");
            assert!((curve.apply(2.0) - 1.0).abs() < 1e-6, "{curve:?} above 1");
        }
    }

    #[test]
    fn curves_are_monotone_at_sample_points() {
        let samples = [0.0, 0.25, 0.5, 0.75, 1.0];
        for curve in [Easing::Linear, Easing::EaseInQuad, Easing::EaseOutQuad] {
            let mut previous = f32::NEG_INFINITY;
            for t in samples {
                let value = curve.apply(t);
                assert!(value >= previous, "{curve:?} dipped at {t}");
                previous = value;
            }
        }
    }

    #[test]
    fn back_overshoots_then_settles() {
        let mut overshoot = f32::MIN;
        for step in 0..=20 {
            let t = 0.75 + step as f32 * 0.01;
            overshoot = overshoot.max(Easing::EaseOutBack.apply(t));
        }
        assert!(overshoot > 1.0);
        assert!((Easing::EaseOutBack.apply(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn quad_easing_is_symmetric_about_the_middle() {
        let a = Easing::EaseInOutQuad.apply(0.25);
        let b = Easing::EaseInOutQuad.apply(0.75);
        assert!((a + b - 1.0).abs() < 1e-6);
    }
}
