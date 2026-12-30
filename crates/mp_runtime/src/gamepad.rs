//! Zero-allocation fixed-capacity gamepad state tracker for cross-platform input.

use serde::{Deserialize, Serialize};

/// Maximum number of simultaneously tracked gamepads.
pub const MAX_GAMEPADS: usize = 4;

/// Number of standard digital buttons per gamepad.
pub const GAMEPAD_BUTTON_COUNT: usize = 14;

/// Number of standard analog axes per gamepad.
pub const GAMEPAD_AXIS_COUNT: usize = 6;

/// Default analog deadzone threshold applied by [`GamepadState::axis`].
pub const DEFAULT_GAMEPAD_DEADZONE: f32 = 0.15;

/// Standard W3C / SDL gamepad button mapping (14 buttons).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GamepadButton {
    /// Bottom face button (A / Cross).
    South,
    /// Right face button (B / Circle).
    East,
    /// Left face button (X / Square).
    West,
    /// Top face button (Y / Triangle).
    North,
    /// Left shoulder bumper (LB / L1).
    LeftBumper,
    /// Right shoulder bumper (RB / R1).
    RightBumper,
    /// Select / Back / Share button.
    Select,
    /// Start / Menu / Options button.
    Start,
    /// Left analog stick click (L3).
    LeftStick,
    /// Right analog stick click (R3).
    RightStick,
    /// D-pad up.
    DPadUp,
    /// D-pad down.
    DPadDown,
    /// D-pad left.
    DPadLeft,
    /// D-pad right.
    DPadRight,
}

impl GamepadButton {
    /// Zero-based bit index (`0..14`) for compact `u16` button masks.
    pub const fn index(self) -> usize {
        match self {
            Self::South => 0,
            Self::East => 1,
            Self::West => 2,
            Self::North => 3,
            Self::LeftBumper => 4,
            Self::RightBumper => 5,
            Self::Select => 6,
            Self::Start => 7,
            Self::LeftStick => 8,
            Self::RightStick => 9,
            Self::DPadUp => 10,
            Self::DPadDown => 11,
            Self::DPadLeft => 12,
            Self::DPadRight => 13,
        }
    }

    /// Single-bit mask in a `u16` button bitfield.
    pub const fn bit(self) -> u16 {
        1u16 << self.index()
    }
}

/// Standard W3C / SDL gamepad axis mapping (6 axes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GamepadAxis {
    /// Left stick horizontal axis (`-1.0..=1.0`).
    LeftX,
    /// Left stick vertical axis (`-1.0..=1.0`).
    LeftY,
    /// Right stick horizontal axis (`-1.0..=1.0`).
    RightX,
    /// Right stick vertical axis (`-1.0..=1.0`).
    RightY,
    /// Left analog trigger (`0.0..=1.0`).
    LeftTrigger,
    /// Right analog trigger (`0.0..=1.0`).
    RightTrigger,
}

impl GamepadAxis {
    /// Zero-based slot index (`0..6`).
    pub const fn index(self) -> usize {
        match self {
            Self::LeftX => 0,
            Self::LeftY => 1,
            Self::RightX => 2,
            Self::RightY => 3,
            Self::LeftTrigger => 4,
            Self::RightTrigger => 5,
        }
    }

    /// Returns `true` for `[0.0, 1.0]` trigger axes rather than `[-1.0, 1.0]` sticks.
    pub const fn is_trigger(self) -> bool {
        matches!(self, Self::LeftTrigger | Self::RightTrigger)
    }
}

/// Fixed-capacity gamepad state performing zero heap allocations per frame.
#[derive(Clone, Debug)]
pub struct GamepadState {
    connected: [bool; MAX_GAMEPADS],
    buttons_down: [u16; MAX_GAMEPADS],
    buttons_just_pressed: [u16; MAX_GAMEPADS],
    buttons_pending_release: [u16; MAX_GAMEPADS],
    axes: [[f32; GAMEPAD_AXIS_COUNT]; MAX_GAMEPADS],
    default_deadzone: f32,
}

impl Default for GamepadState {
    fn default() -> Self {
        Self::new()
    }
}

impl GamepadState {
    /// Create an empty gamepad state with [`DEFAULT_GAMEPAD_DEADZONE`].
    pub const fn new() -> Self {
        Self {
            connected: [false; MAX_GAMEPADS],
            buttons_down: [0; MAX_GAMEPADS],
            buttons_just_pressed: [0; MAX_GAMEPADS],
            buttons_pending_release: [0; MAX_GAMEPADS],
            axes: [[0.0; GAMEPAD_AXIS_COUNT]; MAX_GAMEPADS],
            default_deadzone: DEFAULT_GAMEPAD_DEADZONE,
        }
    }

    /// Update the connection status of gamepad slot `pad`.
    ///
    /// Disconnecting clears that slot's button and axis state cleanly.
    pub fn on_connected(&mut self, pad: usize, connected: bool) {
        if pad >= MAX_GAMEPADS {
            return;
        }
        self.connected[pad] = connected;
        if !connected {
            self.buttons_down[pad] = 0;
            self.buttons_just_pressed[pad] = 0;
            self.buttons_pending_release[pad] = 0;
            self.axes[pad] = [0.0; GAMEPAD_AXIS_COUNT];
        }
    }

    /// Record a button press or release on gamepad slot `pad`.
    ///
    /// Sub-tick releases on a `just_pressed` button remain readable until [`Self::end_tick`].
    pub fn on_button(&mut self, pad: usize, button: GamepadButton, pressed: bool) {
        if pad >= MAX_GAMEPADS {
            return;
        }
        let bit = button.bit();
        if pressed {
            self.connected[pad] = true;
            if (self.buttons_down[pad] & bit) == 0 {
                self.buttons_down[pad] |= bit;
                self.buttons_just_pressed[pad] |= bit;
            }
            self.buttons_pending_release[pad] &= !bit;
        } else if (self.buttons_down[pad] & bit) != 0 {
            if (self.buttons_just_pressed[pad] & bit) != 0 {
                self.buttons_pending_release[pad] |= bit;
            } else {
                self.buttons_down[pad] &= !bit;
            }
        }
    }

    /// Record a raw axis value on gamepad slot `pad`, finite-guarded and clamped.
    pub fn on_axis(&mut self, pad: usize, axis: GamepadAxis, value: f32) {
        if pad >= MAX_GAMEPADS || !value.is_finite() {
            return;
        }
        let clamped = if axis.is_trigger() {
            value.clamp(0.0, 1.0)
        } else {
            value.clamp(-1.0, 1.0)
        };
        self.axes[pad][axis.index()] = clamped;
    }

    /// Return `true` if gamepad slot `pad` is currently connected.
    pub fn is_connected(&self, pad: usize) -> bool {
        self.connected.get(pad).copied().unwrap_or(false)
    }

    /// Return `true` while `button` is held on gamepad slot `pad`.
    pub fn is_button_down(&self, pad: usize, button: GamepadButton) -> bool {
        self.buttons_down
            .get(pad)
            .is_some_and(|mask| (mask & button.bit()) != 0)
    }

    /// Return `true` if `button` was pressed on gamepad slot `pad` during the current tick.
    pub fn is_button_just_pressed(&self, pad: usize, button: GamepadButton) -> bool {
        self.buttons_just_pressed
            .get(pad)
            .is_some_and(|mask| (mask & button.bit()) != 0)
    }

    /// Return the deadzoned axis value using [`DEFAULT_GAMEPAD_DEADZONE`].
    pub fn axis(&self, pad: usize, axis: GamepadAxis) -> f32 {
        self.axis_with_deadzone(pad, axis, self.default_deadzone)
    }

    /// Return the axis value after applying an explicit finite-guarded deadzone.
    pub fn axis_with_deadzone(&self, pad: usize, axis: GamepadAxis, deadzone: f32) -> f32 {
        let Some(slot) = self.axes.get(pad) else {
            return 0.0;
        };
        let raw = slot[axis.index()];
        if !raw.is_finite() {
            return 0.0;
        }
        let dz = if deadzone.is_finite() {
            deadzone.clamp(0.0, 0.99)
        } else {
            0.0
        };
        let abs = raw.abs();
        if abs <= dz {
            return 0.0;
        }
        let rescaled = (abs - dz) / (1.0 - dz);
        let out = if axis.is_trigger() {
            rescaled.clamp(0.0, 1.0)
        } else {
            (rescaled * raw.signum()).clamp(-1.0, 1.0)
        };
        if out.is_finite() { out } else { 0.0 }
    }

    /// Clear edge-triggered `just_pressed` bits and apply deferred sub-tick releases.
    pub fn end_tick(&mut self) {
        for pad in 0..MAX_GAMEPADS {
            self.buttons_down[pad] &= !self.buttons_pending_release[pad];
            self.buttons_pending_release[pad] = 0;
            self.buttons_just_pressed[pad] = 0;
        }
    }

    /// Reset all button and axis state cleanly (e.g. on scene transition or blur).
    pub fn clear(&mut self) {
        self.buttons_down = [0; MAX_GAMEPADS];
        self.buttons_just_pressed = [0; MAX_GAMEPADS];
        self.buttons_pending_release = [0; MAX_GAMEPADS];
        self.axes = [[0.0; GAMEPAD_AXIS_COUNT]; MAX_GAMEPADS];
    }
}

#[cfg(test)]
#[path = "gamepad_tests.rs"]
mod tests;
