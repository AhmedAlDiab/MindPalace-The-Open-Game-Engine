use super::*;

#[test]
fn gamepad_buttons_track_edges_and_sub_tick_taps() {
    let mut gp = GamepadState::new();
    assert!(!gp.is_connected(0));
    assert!(!gp.is_button_down(0, GamepadButton::South));

    gp.on_button(0, GamepadButton::South, true);
    assert!(gp.is_connected(0));
    assert!(gp.is_button_down(0, GamepadButton::South));
    assert!(gp.is_button_just_pressed(0, GamepadButton::South));

    // Sub-tick release stays readable until end_tick.
    gp.on_button(0, GamepadButton::South, false);
    assert!(gp.is_button_down(0, GamepadButton::South));
    assert!(gp.is_button_just_pressed(0, GamepadButton::South));

    gp.end_tick();
    assert!(!gp.is_button_down(0, GamepadButton::South));
    assert!(!gp.is_button_just_pressed(0, GamepadButton::South));

    // Held button clears just_pressed after end_tick and ignores repeat press.
    gp.on_button(1, GamepadButton::North, true);
    gp.end_tick();
    assert!(gp.is_button_down(1, GamepadButton::North));
    assert!(!gp.is_button_just_pressed(1, GamepadButton::North));
    gp.on_button(1, GamepadButton::North, true);
    assert!(!gp.is_button_just_pressed(1, GamepadButton::North));
    gp.on_button(1, GamepadButton::North, false);
    assert!(!gp.is_button_down(1, GamepadButton::North));
}

#[test]
fn gamepad_axes_clamp_apply_deadzone_and_guard_non_finite() {
    let mut gp = GamepadState::new();
    gp.on_axis(0, GamepadAxis::LeftX, 0.10);
    assert_eq!(gp.axis(0, GamepadAxis::LeftX), 0.0);
    assert!(gp.axis_with_deadzone(0, GamepadAxis::LeftX, 0.0) > 0.09);

    gp.on_axis(0, GamepadAxis::LeftX, 2.5);
    assert_eq!(gp.axis(0, GamepadAxis::LeftX), 1.0);
    gp.on_axis(0, GamepadAxis::LeftY, -5.0);
    assert_eq!(gp.axis(0, GamepadAxis::LeftY), -1.0);

    // Non-finite axis input is ignored.
    gp.on_axis(0, GamepadAxis::LeftX, f32::NAN);
    assert_eq!(gp.axis(0, GamepadAxis::LeftX), 1.0);

    // Triggers clamp to [0.0, 1.0].
    gp.on_axis(0, GamepadAxis::LeftTrigger, -0.5);
    assert_eq!(gp.axis(0, GamepadAxis::LeftTrigger), 0.0);
    gp.on_axis(0, GamepadAxis::RightTrigger, 1.8);
    assert_eq!(gp.axis(0, GamepadAxis::RightTrigger), 1.0);

    // Out-of-range pad index is safely ignored.
    gp.on_connected(MAX_GAMEPADS, true);
    gp.on_button(MAX_GAMEPADS, GamepadButton::Start, true);
    gp.on_axis(MAX_GAMEPADS, GamepadAxis::LeftX, 1.0);
    assert!(!gp.is_connected(MAX_GAMEPADS));
    assert!(!gp.is_button_down(MAX_GAMEPADS, GamepadButton::Start));
    assert_eq!(gp.axis(MAX_GAMEPADS, GamepadAxis::LeftX), 0.0);

    // Disconnect clears button & axis state.
    gp.on_button(0, GamepadButton::West, true);
    gp.on_connected(0, false);
    assert!(!gp.is_connected(0));
    assert!(!gp.is_button_down(0, GamepadButton::West));
    assert_eq!(gp.axis(0, GamepadAxis::LeftX), 0.0);
}

#[test]
fn gamepad_clear_resets_buttons_and_axes() {
    let mut gp = GamepadState::new();
    gp.on_connected(2, true);
    gp.on_button(2, GamepadButton::DPadRight, true);
    gp.on_axis(2, GamepadAxis::RightX, 0.8);
    gp.clear();
    assert!(!gp.is_button_down(2, GamepadButton::DPadRight));
    assert!(!gp.is_button_just_pressed(2, GamepadButton::DPadRight));
    assert_eq!(gp.axis(2, GamepadAxis::RightX), 0.0);
}

#[test]
fn gamepad_button_indices_are_distinct_and_fit_u16() {
    let buttons = [
        GamepadButton::South,
        GamepadButton::East,
        GamepadButton::West,
        GamepadButton::North,
        GamepadButton::LeftBumper,
        GamepadButton::RightBumper,
        GamepadButton::Select,
        GamepadButton::Start,
        GamepadButton::LeftStick,
        GamepadButton::RightStick,
        GamepadButton::DPadUp,
        GamepadButton::DPadDown,
        GamepadButton::DPadLeft,
        GamepadButton::DPadRight,
    ];
    let mut mask = 0u16;
    for btn in buttons {
        assert_eq!(mask & btn.bit(), 0);
        mask |= btn.bit();
    }
    assert_eq!(mask.count_ones(), GAMEPAD_BUTTON_COUNT as u32);
}
