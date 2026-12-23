//! Script positions share native capacity and update order, not ownership.

use super::{StableId, TweenPool, TweenProperty, TweenSlot};

impl TweenSlot {
    /// Keep completion independent of rounded f32 positions. Carry the addition
    /// error so even scaled steps below the elapsed clock's ULP accumulate.
    pub(super) fn advance_script(&mut self, dt: f32) -> bool {
        if dt == 0.0 {
            return false;
        }
        let step = f64::from(dt) - self.script_error;
        let next = self.script_elapsed + step;
        self.script_error = (next - self.script_elapsed) - step;
        self.script_elapsed = next;

        let duration = f64::from(self.duration);
        if duration == 0.0 || next > duration || (next == duration && self.script_error <= 0.0) {
            self.value = self.to;
            return true;
        }
        let progress = next / duration;
        for axis in 0..2 {
            let from = f64::from(self.from[axis]);
            self.value[axis] = (from + (f64::from(self.to[axis]) - from) * progress) as f32;
        }
        false
    }

    fn script_position(&self, id: StableId) -> bool {
        self.script_owned
            && self.id == id
            && self.property == TweenProperty::Position
            && (self.active || self.dirty)
    }
}

impl TweenPool {
    pub(crate) fn replace_script_position(
        &mut self,
        id: StableId,
        from: [f32; 2],
        to: [f32; 2],
        seconds: f32,
    ) -> bool {
        // Preserve the f32 interpolation bounds contract even with a wider
        // script clock. Validate before touching a tween or its pending write.
        if crate::motion::duration(seconds).is_err()
            || !from.into_iter().zip(to).all(|(a, b)| {
                let delta = b - a;
                delta.is_finite() && (a + delta).is_finite()
            })
        {
            return false;
        }

        // Retarget in place even if a lower slot was freed. A finished slot
        // still owes its last write until apply_into, unless we own that write.
        let index = self
            .slots
            .iter()
            .position(|s| s.script_position(id))
            .or_else(|| self.slots.iter().position(|s| !s.active && !s.dirty));
        let Some(index) = index else {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        };
        let slot = &mut self.slots[index];
        if !slot.active {
            self.len += 1;
        }
        let from = [from[0], from[1], 0., 0.];
        *slot = TweenSlot {
            active: true,
            dirty: true,
            script_owned: true,
            id,
            property: TweenProperty::Position,
            from,
            to: [to[0], to[1], 0., 0.],
            duration: seconds,
            value: from,
            ..TweenSlot::EMPTY
        };
        true
    }

    pub(crate) fn stop_script_position(&mut self, id: StableId) -> bool {
        let Some(slot) = self.slots.iter_mut().find(|s| s.script_position(id)) else {
            return false;
        };
        if slot.active {
            self.len -= 1;
        }
        *slot = TweenSlot::EMPTY;
        true
    }
}

#[cfg(test)]
mod clock_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tween::{MAX_TWEENS, TweenWrite};
    use mp_core::Easing;
    use mp_ecs::MpWorld;

    const ID: StableId = StableId(7);
    const OTHER: StableId = StableId(8);

    fn native(pool: &mut TweenPool) -> u16 {
        pool.tween(
            ID,
            TweenProperty::Position,
            [0.; 4],
            [10.; 4],
            1.,
            Easing::Linear,
        )
        .unwrap()
    }

    fn writes() -> [TweenWrite; MAX_TWEENS] {
        [TweenWrite {
            id: ID,
            property: TweenProperty::Position,
            value: [0.; 4],
        }; MAX_TWEENS]
    }

    #[test]
    fn native_and_script_starts_protect_each_others_pending_writes() {
        let mut pool = TweenPool::new();
        assert!(pool.replace_script_position(ID, [0.; 2], [3.; 2], 0.));
        assert_eq!(pool.update(1.), 1);
        assert_eq!(native(&mut pool), 1);
        assert_eq!(pool.update(1.), 1);
        assert!(pool.replace_script_position(OTHER, [5.; 2], [6.; 2], 1.));
        assert_eq!(pool.active(), 1);
        let mut out = writes();
        assert_eq!(pool.apply_into(&mut MpWorld::new(), &mut out), 3);
        assert_eq!(out[0].value, [3., 3., 0., 0.]);
        assert_eq!(out[1].value, [10.; 4]);
        assert_eq!(out[2].value, [5., 5., 0., 0.]);
        assert_eq!(native(&mut pool), 0);
        assert!(!pool.stop_script_position(ID));
        assert!(pool.stop_script_position(OTHER));
        assert_eq!(pool.update(1.), 1);
        // A dirty native slot remains immediately reusable by native callers.
        assert_eq!(native(&mut pool), 0);
        assert_eq!(pool.dropped_tweens(), 0);
    }

    #[test]
    fn pending_script_endpoint_blocks_last_native_slot_until_stop() {
        let mut pool = TweenPool::new();
        assert!(pool.replace_script_position(ID, [0.; 2], [3.; 2], 0.));
        for _ in 1..MAX_TWEENS {
            native(&mut pool);
        }
        assert_eq!(pool.update(0.5), 1);
        let result = pool.tween(
            ID,
            TweenProperty::Position,
            [0.; 4],
            [1.; 4],
            1.,
            Easing::Linear,
        );
        assert_eq!(result, None);
        assert_eq!(pool.dropped_tweens(), 1);
        assert!(pool.stop_script_position(ID));
        assert_eq!(pool.active(), MAX_TWEENS - 1);
        assert_eq!(native(&mut pool), 0);
        assert!(!pool.stop_script_position(ID));
        assert_eq!(pool.active(), MAX_TWEENS);
    }

    #[test]
    fn full_pool_retargets_in_place_and_preserves_native_slots() {
        let mut pool = TweenPool::new();
        assert!(pool.replace_script_position(OTHER, [0.; 2], [2.; 2], 1.));
        assert_eq!(native(&mut pool), 1);
        assert!(pool.replace_script_position(ID, [1.; 2], [9.; 2], 1.));
        for _ in 3..MAX_TWEENS {
            native(&mut pool);
        }
        assert!(pool.replace_script_position(ID, [3.; 2], [4.; 2], 1.));
        assert_eq!(pool.active(), MAX_TWEENS);
        assert_eq!(pool.dropped_tweens(), 0);
        assert!(!pool.replace_script_position(StableId(9), [0.; 2], [1.; 2], 1.));
        assert_eq!(pool.dropped_tweens(), 1);
        assert!(pool.stop_script_position(OTHER));
        assert!(pool.replace_script_position(ID, [3.; 2], [5.; 2], 1.));
        assert!(!pool.slots[0].active);
        assert_eq!(pool.slots[2].to, [5., 5., 0., 0.]);
        assert_eq!(native(&mut pool), 0);
        assert!(!pool.stop_script_position(OTHER));
        assert!(pool.stop_script_position(ID));
        assert!(!pool.stop_script_position(ID));
        assert_eq!(pool.active(), MAX_TWEENS - 1);
        assert_eq!(pool.update(1.), MAX_TWEENS - 1);
        let mut out = writes();
        let n = pool.apply_into(&mut MpWorld::new(), &mut out);
        assert_eq!(n, MAX_TWEENS - 1);
        assert!(out[..n].iter().all(|w| w.value == [10.; 4]));
    }

    #[test]
    fn pending_writes_reserve_capacity_until_applied_replaced_or_stopped() {
        let mut pool = TweenPool::new();
        for _ in 0..MAX_TWEENS - 1 {
            native(&mut pool);
        }
        assert!(pool.replace_script_position(ID, [0.; 2], [1.; 2], 1.));
        assert_eq!(pool.update(1.), MAX_TWEENS);
        assert_eq!(pool.active(), 0);
        assert!(!pool.replace_script_position(OTHER, [0.; 2], [2.; 2], 1.));
        assert_eq!(pool.dropped_tweens(), 1);
        pool.dropped = u32::MAX;
        assert!(!pool.replace_script_position(OTHER, [0.; 2], [2.; 2], 1.));
        assert_eq!(pool.dropped_tweens(), u32::MAX);
        assert!(pool.replace_script_position(ID, [5.; 2], [6.; 2], 1.));
        assert_eq!(pool.active(), 1);
        assert_eq!(pool.update(1.), 1);
        assert!(pool.stop_script_position(ID));
        assert_eq!(pool.active(), 0);
        assert!(pool.replace_script_position(OTHER, [7.; 2], [8.; 2], 1.));
        let mut out = writes();
        let mut world = MpWorld::new();
        assert_eq!(pool.apply_into(&mut world, &mut out), MAX_TWEENS);
        assert!(out[..MAX_TWEENS - 1].iter().all(|w| w.value == [10.; 4]));
        assert_eq!(out[MAX_TWEENS - 1].id, OTHER);
        assert_eq!(out[MAX_TWEENS - 1].value, [7., 7., 0., 0.]);
        assert_eq!(pool.apply_into(&mut world, &mut out), 0);
        assert!(pool.replace_script_position(ID, [0.; 2], [1.; 2], 1.));
        assert!(pool.slots[0].script_position(ID));
    }

    #[test]
    fn invalid_retargets_preserve_progress_and_exact_endpoint() {
        let mut pool = TweenPool::new();
        assert!(pool.replace_script_position(ID, [1e30, 0.], [1., 8.], 1.));
        pool.update(0.25);
        for (a, b, time) in [
            (f32::NAN, 0., 1.),
            (0., f32::INFINITY, 1.),
            (-f32::MAX, f32::MAX, 1.),
            (0., 0., f32::MAX),
            (0., 0., f32::NAN),
            (0., 0., -1.),
        ] {
            assert!(!pool.replace_script_position(ID, [0., a], [0., b], time));
        }
        assert_eq!(pool.active(), 1);
        assert_eq!(pool.dropped_tweens(), 0);
        let mut out = writes();
        let mut world = MpWorld::new();
        assert_eq!(pool.apply_into(&mut world, &mut out), 1);
        assert_eq!(out[0].value[1], 2.);
        assert_eq!(pool.update(0.75), 1);
        assert_eq!(pool.apply_into(&mut world, &mut out), 1);
        assert_eq!(out[0].value, [1., 8., 0., 0.]);
        assert!(!pool.stop_script_position(ID));
    }
}
