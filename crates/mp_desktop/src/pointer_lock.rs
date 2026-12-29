//! Desktop cursor grab / pointer-lock state machine and `winit` helper.

use mp_runtime::GameApp;
use winit::window::{CursorGrabMode, Window};

/// Tracks focus, requested lock state, and active cursor grab on desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DesktopPointerLock {
    focused: bool,
    requested: bool,
    locked: bool,
}

impl Default for DesktopPointerLock {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopPointerLock {
    pub(crate) const fn new() -> Self {
        Self {
            focused: true,
            requested: false,
            locked: false,
        }
    }

    pub(crate) const fn should_forward_delta(&self) -> bool {
        self.focused
    }

    pub(crate) fn on_focus(&mut self, focused: bool) -> bool {
        self.focused = focused;
        if !focused && self.locked {
            self.locked = false;
            return true;
        }
        false
    }

    pub(crate) fn on_escape(&mut self) -> bool {
        let active = self.locked || self.requested;
        self.locked = false;
        self.requested = false;
        active
    }

    /// Return `Some(target_locked)` when `window` grab state should change.
    pub(crate) fn next_grab_transition(&mut self, app_requested: bool) -> Option<bool> {
        self.requested = app_requested;
        let desired = self.focused && self.requested;
        if desired != self.locked {
            Some(desired)
        } else {
            None
        }
    }

    pub(crate) fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    pub(crate) const fn is_locked(&self) -> bool {
        self.locked
    }
}

/// Apply `Locked` grab (falling back cleanly to `Confined` on Wayland/headless).
pub(crate) fn apply_cursor_grab(window: &Window, lock: bool) -> bool {
    if lock {
        let grabbed = window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
            .is_ok();
        if grabbed {
            window.set_cursor_visible(false);
        }
        grabbed
    } else {
        let _ = window.set_cursor_grab(CursorGrabMode::None);
        window.set_cursor_visible(true);
        false
    }
}

/// Synchronize `app.pointer_lock_requested()` with the `winit` window grab state.
pub(crate) fn sync(window: &Window, state: &mut DesktopPointerLock, app: &mut GameApp) {
    if let Some(target) = state.next_grab_transition(app.pointer_lock_requested()) {
        let active = apply_cursor_grab(window, target);
        state.set_locked(active);
    }
    app.set_pointer_locked(state.is_locked());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_loss_and_escape_clear_lock_state() {
        let mut lock = DesktopPointerLock::new();
        assert!(lock.should_forward_delta());
        assert_eq!(lock.next_grab_transition(true), Some(true));
        lock.set_locked(true);
        assert_eq!(lock.next_grab_transition(true), None);

        assert!(lock.on_focus(false));
        assert!(!lock.should_forward_delta());
        assert!(!lock.is_locked());
        assert_eq!(lock.next_grab_transition(true), None);

        lock.on_focus(true);
        assert!(lock.should_forward_delta());
        assert_eq!(lock.next_grab_transition(true), Some(true));
        lock.set_locked(true);

        assert!(lock.on_escape());
        assert!(!lock.is_locked());
        assert!(!lock.on_escape());
    }
}
