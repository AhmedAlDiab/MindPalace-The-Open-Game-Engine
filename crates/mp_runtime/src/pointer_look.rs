//! Zero-allocation per-tick relative mouse delta and pointer-lock state.

/// Fixed-size, zero-allocation state for mouse-look deltas, hover cursor, and pointer lock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerLookState {
    delta: [f32; 2],
    wheel: [f32; 2],
    cursor: Option<[f32; 2]>,
    lock_requested: bool,
    locked: bool,
}

impl PointerLookState {
    /// Create a cleared pointer-look state.
    pub const fn new() -> Self {
        Self {
            delta: [0.0, 0.0],
            wheel: [0.0, 0.0],
            cursor: None,
            lock_requested: false,
            locked: false,
        }
    }

    /// Record the latest logical hover cursor position (non-finite values are ignored).
    pub fn on_cursor_move(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.cursor = Some([x, y]);
        }
    }

    /// Clear the current hover cursor position (e.g. on cursor leave or blur).
    pub fn clear_cursor(&mut self) {
        self.cursor = None;
    }

    /// Return the latest logical hover cursor position, if inside the window/canvas.
    pub const fn cursor_pos(&self) -> Option<[f32; 2]> {
        self.cursor
    }

    /// Accumulate a relative mouse delta for the current simulation tick.
    ///
    /// Non-finite inputs (`NaN`, `±Infinity`) and sums that overflow to a
    /// non-finite value are ignored so simulation state stays bounded.
    pub fn on_mouse_delta(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let next_x = self.delta[0] + dx;
        let next_y = self.delta[1] + dy;
        if next_x.is_finite() && next_y.is_finite() {
            self.delta = [next_x, next_y];
        }
    }

    /// Return the accumulated `[dx, dy]` mouse delta for the current tick.
    pub const fn mouse_delta(&self) -> [f32; 2] {
        self.delta
    }

    /// Accumulate a normalized mouse wheel / scroll delta for the current simulation tick.
    ///
    /// Non-finite inputs (`NaN`, `±Infinity`) and sums that overflow to a
    /// non-finite value are ignored so simulation state stays bounded.
    pub fn on_wheel(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let next_x = self.wheel[0] + dx;
        let next_y = self.wheel[1] + dy;
        if next_x.is_finite() && next_y.is_finite() {
            self.wheel = [next_x, next_y];
        }
    }

    /// Return the accumulated `[dx, dy]` wheel delta for the current tick.
    pub const fn wheel_delta(&self) -> [f32; 2] {
        self.wheel
    }

    /// Set whether gameplay wants the host to lock the pointer.
    pub fn set_pointer_lock_requested(&mut self, locked: bool) {
        self.lock_requested = locked;
    }

    /// Return `true` when gameplay currently requests pointer lock.
    pub const fn pointer_lock_requested(&self) -> bool {
        self.lock_requested
    }

    /// Record whether the host actually holds a pointer lock/grab.
    pub fn set_pointer_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// Return `true` when the host reports an active pointer lock/grab.
    pub const fn is_pointer_locked(&self) -> bool {
        self.locked
    }

    /// Clear accumulated per-tick mouse and wheel deltas after an active simulation tick.
    pub fn end_tick(&mut self) {
        self.delta = [0.0, 0.0];
        self.wheel = [0.0, 0.0];
    }

    /// Reset pending deltas, hover cursor, and lock request on scene transition or reload.
    pub fn clear_scene_input(&mut self) {
        self.delta = [0.0, 0.0];
        self.wheel = [0.0, 0.0];
        self.cursor = None;
        self.lock_requested = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulates_finite_deltas_and_ignores_non_finite() {
        let mut state = PointerLookState::new();
        assert_eq!(state.mouse_delta(), [0.0, 0.0]);
        state.on_mouse_delta(1.5, -2.0);
        state.on_mouse_delta(0.5, 4.0);
        assert_eq!(state.mouse_delta(), [2.0, 2.0]);

        state.on_mouse_delta(f32::NAN, 1.0);
        state.on_mouse_delta(1.0, f32::INFINITY);
        state.on_mouse_delta(f32::NEG_INFINITY, 0.0);
        assert_eq!(state.mouse_delta(), [2.0, 2.0]);

        state.on_mouse_delta(f32::MAX, 0.0);
        assert_eq!(state.mouse_delta(), [f32::MAX, 2.0]);
        state.on_mouse_delta(f32::MAX, 0.0);
        assert_eq!(state.mouse_delta(), [f32::MAX, 2.0]);
    }

    #[test]
    fn end_tick_clears_delta_and_clear_scene_input_resets_request() {
        let mut state = PointerLookState::new();
        state.set_pointer_lock_requested(true);
        state.set_pointer_locked(true);
        state.on_mouse_delta(3.0, -4.0);

        state.end_tick();
        assert_eq!(state.mouse_delta(), [0.0, 0.0]);
        assert!(state.pointer_lock_requested());
        assert!(state.is_pointer_locked());

        state.on_mouse_delta(7.0, 8.0);
        state.clear_scene_input();
        assert_eq!(state.mouse_delta(), [0.0, 0.0]);
        assert!(!state.pointer_lock_requested());
        assert!(state.is_pointer_locked());
    }

    #[test]
    fn mouse_delta_survives_hitstop_until_active_fixed_tick() {
        use crate::{FixedStage, GameApp};
        use std::sync::{Arc, Mutex};

        let seen = Arc::new(Mutex::new(Vec::<[f32; 2]>::new()));
        let seen_ref = Arc::clone(&seen);
        let scene: mp_schema::Scene = serde_json::from_str(
            r#"{"version":1,"name":"look","canvas":{"width":200,"height":200},"root_entities":[]}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 7).unwrap();
        app.insert_resource(seen_ref);
        app.add_fixed_system(FixedStage::Update, |app| {
            let delta = app.mouse_delta();
            if let Some(log) = app.resource::<Arc<Mutex<Vec<[f32; 2]>>>>() {
                log.lock().unwrap().push(delta);
            }
        });

        app.on_mouse_delta(4.0, -1.5);
        app.time_control_mut().hitstop(2);
        app.step();
        app.step();
        assert_eq!(
            app.mouse_delta(),
            [4.0, -1.5],
            "delta must be preserved during hitstop"
        );
        assert!(seen.lock().unwrap().is_empty());

        app.on_mouse_delta(2.0, 0.5);
        app.step();
        assert_eq!(*seen.lock().unwrap(), vec![[6.0, -1.0]]);
        assert_eq!(app.mouse_delta(), [0.0, 0.0]);
    }

    #[test]
    fn wheel_delta_accumulates_and_survives_hitstop_until_active_tick() {
        use crate::{FixedStage, GameApp};
        use std::sync::{Arc, Mutex};

        let seen = Arc::new(Mutex::new(Vec::<[f32; 2]>::new()));
        let seen_ref = Arc::clone(&seen);
        let scene: mp_schema::Scene = serde_json::from_str(
            r#"{"version":1,"name":"wheel","canvas":{"width":200,"height":200},"root_entities":[]}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 7).unwrap();
        app.insert_resource(seen_ref);
        app.add_fixed_system(FixedStage::Update, |app| {
            let wheel = app.wheel_delta();
            if let Some(log) = app.resource::<Arc<Mutex<Vec<[f32; 2]>>>>() {
                log.lock().unwrap().push(wheel);
            }
        });

        app.on_wheel(1.5, -16.0);
        app.on_wheel(f32::NAN, 8.0);
        app.on_wheel(0.5, f32::INFINITY);
        app.time_control_mut().hitstop(2);
        app.step();
        app.step();
        assert_eq!(app.wheel_delta(), [1.5, -16.0]);
        assert!(seen.lock().unwrap().is_empty());

        app.on_wheel(0.5, 4.0);
        app.step();
        assert_eq!(*seen.lock().unwrap(), vec![[2.0, -12.0]]);
        assert_eq!(app.wheel_delta(), [0.0, 0.0]);
    }

    #[test]
    fn hover_cursor_tracks_finite_positions_and_clears_on_scene_reset() {
        let mut state = PointerLookState::new();
        assert_eq!(state.cursor_pos(), None);
        state.on_cursor_move(12.5, 34.5);
        assert_eq!(state.cursor_pos(), Some([12.5, 34.5]));
        state.on_cursor_move(f32::NAN, 10.0);
        state.on_cursor_move(10.0, f32::INFINITY);
        assert_eq!(state.cursor_pos(), Some([12.5, 34.5]));
        state.end_tick();
        assert_eq!(state.cursor_pos(), Some([12.5, 34.5]));
        state.clear_cursor();
        assert_eq!(state.cursor_pos(), None);
        state.on_cursor_move(1.0, 2.0);
        state.clear_scene_input();
        assert_eq!(state.cursor_pos(), None);
    }
}
