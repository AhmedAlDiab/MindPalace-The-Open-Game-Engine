//! Zero-allocation throttled haptic ramp helper.

use mp_platform::{HapticKind, HapticPrimitive};
use mp_runtime::{GameApp, HapticRequest};

/// Rate-limited haptic emitter that escalates intensity/primitives without
/// flooding the bounded Android vibrator request queue.
#[derive(Clone, Copy, Debug)]
pub struct HapticRamp {
    min_interval_secs: f32,
    last_emit_secs: Option<f32>,
    emitted: u32,
    throttled: u32,
}

impl HapticRamp {
    /// Create a new instance.
    pub fn new(min_interval_secs: f32) -> Self {
        let min_interval_secs = if min_interval_secs.is_finite() {
            min_interval_secs.max(0.0)
        } else {
            0.05
        };
        Self {
            min_interval_secs,
            last_emit_secs: None,
            emitted: 0,
            throttled: 0,
        }
    }

    /// Emitted count.
    pub fn emitted_count(&self) -> u32 {
        self.emitted
    }

    /// Throttled count.
    pub fn throttled_count(&self) -> u32 {
        self.throttled
    }

    /// Reset state to initial defaults.
    pub fn reset(&mut self) {
        self.last_emit_secs = None;
        self.emitted = 0;
        self.throttled = 0;
    }

    /// Emit a throttled haptic escalation onto `app`.
    /// Returns `true` when enqueued, `false` when throttled or queue-full.
    pub fn trigger(&mut self, now_secs: f32, intensity: f32, app: &mut GameApp) -> bool {
        if !now_secs.is_finite() || !intensity.is_finite() {
            self.throttled = self.throttled.saturating_add(1);
            return false;
        }
        if let Some(last) = self.last_emit_secs
            && now_secs - last < self.min_interval_secs
        {
            self.throttled = self.throttled.saturating_add(1);
            return false;
        }
        let clamped = intensity.clamp(0.0, 1.0);
        let req = if clamped < 0.35 {
            HapticRequest::Primitive {
                primitive: HapticPrimitive::Tick,
                intensity: clamped.max(0.1),
            }
        } else if clamped < 0.75 {
            HapticRequest::Primitive {
                primitive: HapticPrimitive::Click,
                intensity: clamped,
            }
        } else {
            HapticRequest::Kind(HapticKind::Heavy)
        };
        if app.request_haptic(req) {
            self.last_emit_secs = Some(now_secs);
            self.emitted = self.emitted.saturating_add(1);
            true
        } else {
            self.throttled = self.throttled.saturating_add(1);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttles_bursts_and_escalates_requests() {
        let scene = serde_json::from_str(
            r#"{"version":1,"name":"hap","canvas":{"width":100,"height":100,"background":[0,0,0,1]},"root_entities":[]}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        let mut ramp = HapticRamp::new(0.05);
        assert!(ramp.trigger(0.0, 0.2, &mut app));
        assert!(!ramp.trigger(0.02, 0.9, &mut app));
        assert!(ramp.trigger(0.06, 0.5, &mut app));
        assert!(ramp.trigger(0.12, 0.9, &mut app));
        assert_eq!(ramp.emitted_count(), 3);
        assert_eq!(ramp.throttled_count(), 1);
        let drained: Vec<HapticRequest> = app.take_haptics().collect();
        assert_eq!(drained.len(), 3);
        assert!(matches!(drained[2], HapticRequest::Kind(HapticKind::Heavy)));
    }

    #[test]
    fn non_finite_and_backwards_clock_inputs_stay_safe() {
        let scene = serde_json::from_str(
            r#"{"version":1,"name":"hap","canvas":{"width":100,"height":100,"background":[0,0,0,1]},"root_entities":[]}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        let mut ramp = HapticRamp::new(f32::NAN);
        assert!(!ramp.trigger(f32::NAN, 0.5, &mut app));
        assert!(!ramp.trigger(0.1, f32::INFINITY, &mut app));
        assert!(ramp.trigger(1.0, 0.5, &mut app));
        assert!(!ramp.trigger(0.5, 0.5, &mut app));
        assert_eq!(ramp.emitted_count(), 1);
        assert_eq!(ramp.throttled_count(), 3);

        let mut immediate = HapticRamp::new(0.0);
        assert!(immediate.trigger(0.0, 0.2, &mut app));
        assert!(immediate.trigger(0.0, 0.2, &mut app));
        assert_eq!(immediate.emitted_count(), 2);
    }
}
