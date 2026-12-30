//! Portable pointer-lock and relative mouse-delta state for the browser host.

/// Host action emitted when gameplay changes its pointer-lock request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointerLockAction {
    None,
    Request,
    Exit,
}

/// Tracks pointer-lock requests, active lock state, and pending relative motion.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PointerLookInput {
    pending_delta: [f32; 2],
    locked: bool,
    requested: bool,
}

impl PointerLookInput {
    pub(crate) const fn new() -> Self {
        Self {
            pending_delta: [0.0, 0.0],
            locked: false,
            requested: false,
        }
    }

    /// Accumulate relative motion while locked or while a lock request is active.
    pub(crate) fn on_mouse_move(&mut self, dx: f32, dy: f32) {
        if !(self.locked || self.requested) || !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let next_x = self.pending_delta[0] + dx;
        let next_y = self.pending_delta[1] + dy;
        if next_x.is_finite() && next_y.is_finite() {
            self.pending_delta = [next_x, next_y];
        }
    }

    /// Drain accumulated `[dx, dy]` mouse delta since the previous frame.
    pub(crate) fn take_delta(&mut self) -> [f32; 2] {
        let delta = self.pending_delta;
        self.pending_delta = [0.0, 0.0];
        delta
    }

    pub(crate) fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    pub(crate) const fn is_locked(&self) -> bool {
        self.locked
    }

    /// Update the desired lock state and return any host transition needed.
    pub(crate) fn set_requested(&mut self, requested: bool) -> PointerLockAction {
        if self.requested == requested {
            return PointerLockAction::None;
        }
        self.requested = requested;
        if requested {
            PointerLockAction::Request
        } else {
            PointerLockAction::Exit
        }
    }

    /// Whether the next user gesture should retry `requestPointerLock`.
    pub(crate) const fn should_request_on_gesture(&self) -> bool {
        self.requested && !self.locked
    }

    /// Clear lock state and discard buffered relative motion on blur or hide.
    pub(crate) fn on_blur_or_hidden(&mut self) {
        self.locked = false;
        self.pending_delta = [0.0, 0.0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_motion_when_unlocked_and_unrequested() {
        let mut input = PointerLookInput::new();
        input.on_mouse_move(10.0, -5.0);
        assert_eq!(input.take_delta(), [0.0, 0.0]);
    }

    #[test]
    fn accumulates_when_requested_or_locked_and_guards_non_finite() {
        let mut input = PointerLookInput::new();
        assert_eq!(input.set_requested(true), PointerLockAction::Request);
        assert_eq!(input.set_requested(true), PointerLockAction::None);
        assert!(input.should_request_on_gesture());

        input.on_mouse_move(2.0, -3.0);
        input.on_mouse_move(f32::NAN, 99.0);
        input.on_mouse_move(1.5, f32::INFINITY);
        assert_eq!(input.take_delta(), [2.0, -3.0]);
        assert_eq!(input.take_delta(), [0.0, 0.0]);

        input.set_locked(true);
        assert!(!input.should_request_on_gesture());
        input.on_mouse_move(-4.0, 6.0);
        assert_eq!(input.take_delta(), [-4.0, 6.0]);
    }

    #[test]
    fn blur_clears_lock_and_delta_and_exit_transitions() {
        let mut input = PointerLookInput::new();
        input.set_requested(true);
        input.set_locked(true);
        input.on_mouse_move(5.0, 5.0);

        input.on_blur_or_hidden();
        assert!(!input.is_locked());
        assert_eq!(input.take_delta(), [0.0, 0.0]);
        assert!(input.should_request_on_gesture());

        assert_eq!(input.set_requested(false), PointerLockAction::Exit);
        assert!(!input.should_request_on_gesture());
    }
}
