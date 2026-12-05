//! Pointer input state for the desktop preview.
//!
//! Desktop windows deliver `CursorMoved` even when no button is held. Mobile
//! touch only moves an entity while a finger is on the glass, so the preview
//! tracks the left button and only emits `Move` events between `Down` and `Up`.
//! `Up`/`Cancel` are emitted for completeness but never reposition anything.

use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton};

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
                x: 100.0,
                y: 100.0,
                phase: TouchPhase::Down,
            })
        );
        assert_eq!(
            state.cursor_moved(position(120.0, 140.0)),
            Some(TouchEvent {
                x: 120.0,
                y: 140.0,
                phase: TouchPhase::Move,
            })
        );
        assert_eq!(
            state.mouse_input(ElementState::Released, MouseButton::Left),
            Some(TouchEvent {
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
                x: 1.0,
                y: 2.0,
                phase: TouchPhase::Move,
            }),
            "the first sample while held is a drag"
        );
    }

    #[test]
    fn right_click_is_ignored() {
        let mut state = PointerState::default();
        state.cursor_moved(position(5.0, 5.0));
        assert_eq!(
            state.mouse_input(ElementState::Pressed, MouseButton::Right),
            None
        );
        assert!(!state.left_button_down);
    }

    #[test]
    fn focus_loss_cancels_an_active_drag() {
        let mut state = PointerState::default();
        state.cursor_moved(position(50.0, 60.0));
        state.mouse_input(ElementState::Pressed, MouseButton::Left);

        assert_eq!(
            state.focused(false),
            Some(TouchEvent {
                x: 50.0,
                y: 60.0,
                phase: TouchPhase::Cancel,
            })
        );
        assert!(!state.left_button_down);
        assert_eq!(state.cursor_moved(position(70.0, 80.0)), None);
    }
}
