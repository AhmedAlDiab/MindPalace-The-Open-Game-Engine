//! Compact `Copy` input bindings shared by [`crate::ActionMap`].

use crate::GameApp;
use crate::TouchPhase;
use crate::action_map::MAX_ACTION_NAME_BYTES;
use crate::gamepad::{GamepadAxis, GamepadButton};

/// Compact `Copy` input binding referencing keyboard, gamepad, or pointer sources.
#[derive(Clone, Copy, Debug)]
pub enum InputBinding {
    /// Static canonical keyboard code (e.g. `"Space"`, `"KeyW"`).
    Key(&'static str),
    /// Fixed-buffer owned canonical keyboard code for runtime rebinding with zero heap allocs.
    OwnedKey([u8; MAX_ACTION_NAME_BYTES], u8),
    /// Digital button on a specific gamepad slot (`0..MAX_GAMEPADS`).
    GamepadButton {
        /// Gamepad slot index.
        pad: u8,
        /// Button identifier.
        button: GamepadButton,
    },
    /// Analog axis direction crossing `threshold` on a specific gamepad slot.
    GamepadAxis {
        /// Gamepad slot index.
        pad: u8,
        /// Axis identifier.
        axis: GamepadAxis,
        /// When `true`, positive deflections match; when `false`, negative deflections match.
        positive: bool,
        /// Minimum magnitude in `(0.0, 1.0]` required to trigger the binding.
        threshold: f32,
    },
    /// Pointer or touch identifier active in [`GameApp::touch_events`].
    Pointer(u32),
}

impl InputBinding {
    /// Build an [`InputBinding::OwnedKey`] from a runtime string without allocating.
    pub fn owned_key(code: &str) -> Self {
        let mut buf = [0u8; MAX_ACTION_NAME_BYTES];
        let end = truncate_utf8(code, MAX_ACTION_NAME_BYTES);
        buf[..end].copy_from_slice(&code.as_bytes()[..end]);
        Self::OwnedKey(buf, end as u8)
    }

    pub(crate) fn key_str(&self) -> Option<&str> {
        match self {
            Self::Key(s) => Some(s),
            Self::OwnedKey(buf, len) => core::str::from_utf8(&buf[..*len as usize]).ok(),
            _ => None,
        }
    }

    pub(crate) fn conflicts_with(&self, other: &Self) -> bool {
        match (self.key_str(), other.key_str()) {
            (Some(a), Some(b)) => a == b,
            _ => self == other,
        }
    }
}

impl PartialEq for InputBinding {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Key(a), Self::Key(b)) => a == b,
            (Self::OwnedKey(a, al), Self::OwnedKey(b, bl)) => {
                al == bl && a[..*al as usize] == b[..*bl as usize]
            }
            (Self::Key(a), Self::OwnedKey(b, bl)) | (Self::OwnedKey(b, bl), Self::Key(a)) => {
                a.as_bytes() == &b[..*bl as usize]
            }
            (
                Self::GamepadButton {
                    pad: p1,
                    button: b1,
                },
                Self::GamepadButton {
                    pad: p2,
                    button: b2,
                },
            ) => p1 == p2 && b1 == b2,
            (
                Self::GamepadAxis {
                    pad: p1,
                    axis: a1,
                    positive: pos1,
                    threshold: t1,
                },
                Self::GamepadAxis {
                    pad: p2,
                    axis: a2,
                    positive: pos2,
                    threshold: t2,
                },
            ) => p1 == p2 && a1 == a2 && pos1 == pos2 && t1.to_bits() == t2.to_bits(),
            (Self::Pointer(a), Self::Pointer(b)) => a == b,
            _ => false,
        }
    }
}

pub(crate) fn sample_binding(app: &GameApp, binding: &InputBinding) -> (bool, bool) {
    match binding {
        InputBinding::Key(_) | InputBinding::OwnedKey(_, _) => {
            let Some(code) = binding.key_str() else {
                return (false, false);
            };
            (app.is_key_down(code), app.is_key_just_pressed(code))
        }
        InputBinding::GamepadButton { pad, button } => {
            let p = usize::from(*pad);
            (
                app.is_gamepad_button_down(p, *button),
                app.is_gamepad_button_just_pressed(p, *button),
            )
        }
        InputBinding::GamepadAxis {
            pad,
            axis,
            positive,
            threshold,
        } => {
            let val = app.gamepad_axis(usize::from(*pad), *axis);
            let thresh = if threshold.is_finite() {
                threshold.clamp(0.01, 1.0)
            } else {
                0.5
            };
            let active = if *positive {
                val >= thresh
            } else {
                val <= -thresh
            };
            (active, false)
        }
        InputBinding::Pointer(id) => {
            let mut down = false;
            let mut edge = false;
            for ev in app.touch_events() {
                if ev.pointer_id == *id {
                    match ev.phase {
                        TouchPhase::Down => {
                            down = true;
                            edge = true;
                        }
                        TouchPhase::Move => down = true,
                        TouchPhase::Up | TouchPhase::Cancel => down = false,
                    }
                }
            }
            (down, edge)
        }
    }
}

pub(crate) fn truncate_utf8(s: &str, max_bytes: usize) -> usize {
    if s.len() <= max_bytes {
        return s.len();
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    end
}
