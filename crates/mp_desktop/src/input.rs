//! Pointer input state for the desktop preview.
//!
//! Desktop windows deliver `CursorMoved` even when no button is held. Mobile
//! touch only moves an entity while a finger is on the glass, so the preview
//! tracks the left button and only emits `Move` events between `Down` and `Up`.
//! `Up`/`Cancel` are emitted for completeness but never reposition anything.
//!
//! Left-button samples use pointer id `0`. Right-button press synthesizes a
//! deterministic one-frame secondary tap (`Down` immediately followed by `Up`)
//! on [`SECONDARY_POINTER_ID`] (`1`), matching a second finger on Android so
//! two-finger gestures and secondary actions can be tested on desktop without
//! ever leaving a stuck pointer behind. Keyboard `Space` is forwarded directly
//! to [`mp_runtime::GameApp`] as DOM key code `"Space"`.

use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton};

/// Stable synthetic pointer id (`1`) emitted for right-click secondary taps.
///
/// Desktop right-click always emits an immediate `Down` + `Up` pair on this id
/// so it never conflicts with a primary left-button drag on pointer id `0` and
/// never strands an active pointer if the button is released later or unfocused.
pub const SECONDARY_POINTER_ID: u32 = 1;

/// The touch phase a pointer sample maps to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
    Cancel,
}

/// One normalised pointer sample in physical window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchEvent {
    pub pointer_id: u32,
    pub x: f64,
    pub y: f64,
    pub phase: TouchPhase,
}

/// Mouse-to-touch state machine.
#[derive(Debug, Default)]
pub struct PointerState {
    cursor: Option<PhysicalPosition<f64>>,
    left_button_down: bool,
}

impl PointerState {
    /// Record a hover/drag sample. Hovering never produces an event.
    pub fn cursor_moved(&mut self, position: PhysicalPosition<f64>) -> Option<TouchEvent> {
        self.cursor = Some(position);
        if self.left_button_down {
            self.event(TouchPhase::Move)
        } else {
            None
        }
    }

    /// Map a mouse button transition to `Down`/`Up`.
    pub fn mouse_input(&mut self, state: ElementState, button: MouseButton) -> Option<TouchEvent> {
        if button != MouseButton::Left {
            return None;
        }
        match state {
            ElementState::Pressed if !self.left_button_down => {
                self.left_button_down = true;
                self.event(TouchPhase::Down)
            }
            ElementState::Pressed => None,
            ElementState::Released if self.left_button_down => {
                self.left_button_down = false;
                self.event(TouchPhase::Up)
            }
            ElementState::Released => None,
        }
    }

    /// Emit a synthetic one-frame tap for a right click.
    ///
    /// Both events are produced on the press, so a held button cannot create a
    /// stuck pointer and the game sees exactly one quick tap. The tap uses
    /// pointer id [`SECONDARY_POINTER_ID`] so it never disturbs an active left
    /// drag.
    pub fn secondary_tap(&self) -> Option<[TouchEvent; 2]> {
        let cursor = self.cursor?;
        Some([
            TouchEvent {
                pointer_id: SECONDARY_POINTER_ID,
                x: cursor.x,
                y: cursor.y,
                phase: TouchPhase::Down,
            },
            TouchEvent {
                pointer_id: SECONDARY_POINTER_ID,
                x: cursor.x,
                y: cursor.y,
                phase: TouchPhase::Up,
            },
        ])
    }

    /// Losing focus mid-drag emits `Cancel` and clears the button state so the
    /// preview cannot get stuck moving the entity on hover afterwards.
    pub fn focused(&mut self, focused: bool) -> Option<TouchEvent> {
        if !focused && self.left_button_down {
            self.left_button_down = false;
            self.event(TouchPhase::Cancel)
        } else {
            None
        }
    }

    fn event(&self, phase: TouchPhase) -> Option<TouchEvent> {
        self.cursor.map(|cursor| TouchEvent {
            pointer_id: 0,
            x: cursor.x,
            y: cursor.y,
            phase,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(x: f64, y: f64) -> PhysicalPosition<f64> {
        PhysicalPosition::new(x, y)
    }

    #[test]
    fn hover_emits_no_touch_events() {
        let mut state = PointerState::default();
        assert_eq!(state.cursor_moved(position(10.0, 20.0)), None);
        assert_eq!(state.cursor_moved(position(30.0, 40.0)), None);
        assert!(!state.left_button_down);
        assert_eq!(state.cursor, Some(position(30.0, 40.0)));
    }

    #[test]
    fn drag_emits_down_move_up_only_between_press_and_release() {
        let mut state = PointerState::default();

        assert_eq!(
            state.cursor_moved(position(100.0, 100.0)),
            None,
            "hover before press stays silent"
        );
        assert_eq!(
            state.mouse_input(ElementState::Pressed, MouseButton::Left),
            Some(TouchEvent {
                pointer_id: 0,
                x: 100.0,
                y: 100.0,
                phase: TouchPhase::Down,
            })
        );
        assert_eq!(
            state.cursor_moved(position(120.0, 140.0)),
            Some(TouchEvent {
                pointer_id: 0,
                x: 120.0,
                y: 140.0,
                phase: TouchPhase::Move,
            })
        );
        assert_eq!(
            state.mouse_input(ElementState::Released, MouseButton::Left),
            Some(TouchEvent {
                pointer_id: 0,
                x: 120.0,
                y: 140.0,
                phase: TouchPhase::Up,
            })
        );
        assert_eq!(
            state.cursor_moved(position(200.0, 200.0)),
            None,
            "hover after release must not move again"
        );
    }

    #[test]
    fn press_without_a_cursor_holds_the_button_without_an_event() {
        let mut state = PointerState::default();
        assert_eq!(
            state.mouse_input(ElementState::Pressed, MouseButton::Left),
            None,
            "a press before any cursor sample has no position"
        );
        assert!(state.left_button_down);
        assert_eq!(
            state.cursor_moved(position(1.0, 2.0)),
            Some(TouchEvent {
                pointer_id: 0,
                x: 1.0,
                y: 2.0,
                phase: TouchPhase::Move,
            }),
            "the first sample while held is a drag"
        );
    }

    #[test]
    fn right_click_does_not_start_a_drag_and_synthesises_a_secondary_tap() {
        let mut state = PointerState::default();
        state.cursor_moved(position(5.0, 5.0));
        assert_eq!(
            state.mouse_input(ElementState::Pressed, MouseButton::Right),
            None
        );
        assert!(!state.left_button_down);
        let [down, up] = state.secondary_tap().expect("cursor is known");
        assert_eq!(down.pointer_id, SECONDARY_POINTER_ID);
        assert_eq!(down.phase, TouchPhase::Down);
        assert_eq!(up.pointer_id, SECONDARY_POINTER_ID);
        assert_eq!(up.phase, TouchPhase::Up);
        assert_eq!((down.x, down.y), (5.0, 5.0));
    }

    #[test]
    fn secondary_tap_needs_a_cursor() {
        let state = PointerState::default();
        assert_eq!(state.secondary_tap(), None);
    }

    #[test]
    fn focus_loss_cancels_an_active_drag() {
        let mut state = PointerState::default();
        state.cursor_moved(position(50.0, 60.0));
        state.mouse_input(ElementState::Pressed, MouseButton::Left);

        assert_eq!(
            state.focused(false),
            Some(TouchEvent {
                pointer_id: 0,
                x: 50.0,
                y: 60.0,
                phase: TouchPhase::Cancel,
            })
        );
        assert!(!state.left_button_down);
        assert_eq!(state.cursor_moved(position(70.0, 80.0)), None);
    }
}
