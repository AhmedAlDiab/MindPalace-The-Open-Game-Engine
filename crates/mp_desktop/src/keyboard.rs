//! Canonical keyboard code mapping from `winit` to DOM `KeyboardEvent.code` strings.

use winit::keyboard::KeyCode;

/// Map a physical `winit` [`KeyCode`] to its canonical DOM `KeyboardEvent.code` string.
///
/// Returns `None` for keys not forwarded to gameplay scripts/plugins (for example
/// preview hotkeys like `F1`–`F12` or `Escape`).
pub fn key_code_to_dom(code: KeyCode) -> Option<&'static str> {
    match code {
        KeyCode::KeyA => Some("KeyA"),
        KeyCode::KeyB => Some("KeyB"),
        KeyCode::KeyC => Some("KeyC"),
        KeyCode::KeyD => Some("KeyD"),
        KeyCode::KeyE => Some("KeyE"),
        KeyCode::KeyF => Some("KeyF"),
        KeyCode::KeyG => Some("KeyG"),
        KeyCode::KeyH => Some("KeyH"),
        KeyCode::KeyI => Some("KeyI"),
        KeyCode::KeyJ => Some("KeyJ"),
        KeyCode::KeyK => Some("KeyK"),
        KeyCode::KeyL => Some("KeyL"),
        KeyCode::KeyM => Some("KeyM"),
        KeyCode::KeyN => Some("KeyN"),
        KeyCode::KeyO => Some("KeyO"),
        KeyCode::KeyP => Some("KeyP"),
        KeyCode::KeyQ => Some("KeyQ"),
        KeyCode::KeyR => Some("KeyR"),
        KeyCode::KeyS => Some("KeyS"),
        KeyCode::KeyT => Some("KeyT"),
        KeyCode::KeyU => Some("KeyU"),
        KeyCode::KeyV => Some("KeyV"),
        KeyCode::KeyW => Some("KeyW"),
        KeyCode::KeyX => Some("KeyX"),
        KeyCode::KeyY => Some("KeyY"),
        KeyCode::KeyZ => Some("KeyZ"),
        KeyCode::Digit0 => Some("Digit0"),
        KeyCode::Digit1 => Some("Digit1"),
        KeyCode::Digit2 => Some("Digit2"),
        KeyCode::Digit3 => Some("Digit3"),
        KeyCode::Digit4 => Some("Digit4"),
        KeyCode::Digit5 => Some("Digit5"),
        KeyCode::Digit6 => Some("Digit6"),
        KeyCode::Digit7 => Some("Digit7"),
        KeyCode::Digit8 => Some("Digit8"),
        KeyCode::Digit9 => Some("Digit9"),
        KeyCode::ArrowUp => Some("ArrowUp"),
        KeyCode::ArrowDown => Some("ArrowDown"),
        KeyCode::ArrowLeft => Some("ArrowLeft"),
        KeyCode::ArrowRight => Some("ArrowRight"),
        KeyCode::Space => Some("Space"),
        KeyCode::Enter => Some("Enter"),
        KeyCode::Tab => Some("Tab"),
        KeyCode::Backspace => Some("Backspace"),
        KeyCode::ShiftLeft => Some("ShiftLeft"),
        KeyCode::ShiftRight => Some("ShiftRight"),
        KeyCode::ControlLeft => Some("ControlLeft"),
        KeyCode::ControlRight => Some("ControlRight"),
        KeyCode::AltLeft => Some("AltLeft"),
        KeyCode::AltRight => Some("AltRight"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_letters_digits_arrows_and_modifiers() {
        let letters = [
            (KeyCode::KeyA, "KeyA"),
            (KeyCode::KeyB, "KeyB"),
            (KeyCode::KeyC, "KeyC"),
            (KeyCode::KeyD, "KeyD"),
            (KeyCode::KeyE, "KeyE"),
            (KeyCode::KeyF, "KeyF"),
            (KeyCode::KeyG, "KeyG"),
            (KeyCode::KeyH, "KeyH"),
            (KeyCode::KeyI, "KeyI"),
            (KeyCode::KeyJ, "KeyJ"),
            (KeyCode::KeyK, "KeyK"),
            (KeyCode::KeyL, "KeyL"),
            (KeyCode::KeyM, "KeyM"),
            (KeyCode::KeyN, "KeyN"),
            (KeyCode::KeyO, "KeyO"),
            (KeyCode::KeyP, "KeyP"),
            (KeyCode::KeyQ, "KeyQ"),
            (KeyCode::KeyR, "KeyR"),
            (KeyCode::KeyS, "KeyS"),
            (KeyCode::KeyT, "KeyT"),
            (KeyCode::KeyU, "KeyU"),
            (KeyCode::KeyV, "KeyV"),
            (KeyCode::KeyW, "KeyW"),
            (KeyCode::KeyX, "KeyX"),
            (KeyCode::KeyY, "KeyY"),
            (KeyCode::KeyZ, "KeyZ"),
        ];
        for (key, expected) in letters {
            assert_eq!(key_code_to_dom(key), Some(expected));
        }
        let digits = [
            (KeyCode::Digit0, "Digit0"),
            (KeyCode::Digit1, "Digit1"),
            (KeyCode::Digit2, "Digit2"),
            (KeyCode::Digit3, "Digit3"),
            (KeyCode::Digit4, "Digit4"),
            (KeyCode::Digit5, "Digit5"),
            (KeyCode::Digit6, "Digit6"),
            (KeyCode::Digit7, "Digit7"),
            (KeyCode::Digit8, "Digit8"),
            (KeyCode::Digit9, "Digit9"),
        ];
        for (key, expected) in digits {
            assert_eq!(key_code_to_dom(key), Some(expected));
        }
        for (key, expected) in [
            (KeyCode::ArrowUp, "ArrowUp"),
            (KeyCode::ArrowDown, "ArrowDown"),
            (KeyCode::ArrowLeft, "ArrowLeft"),
            (KeyCode::ArrowRight, "ArrowRight"),
            (KeyCode::Space, "Space"),
            (KeyCode::Enter, "Enter"),
            (KeyCode::Tab, "Tab"),
            (KeyCode::Backspace, "Backspace"),
            (KeyCode::ShiftLeft, "ShiftLeft"),
            (KeyCode::ShiftRight, "ShiftRight"),
            (KeyCode::ControlLeft, "ControlLeft"),
            (KeyCode::ControlRight, "ControlRight"),
            (KeyCode::AltLeft, "AltLeft"),
            (KeyCode::AltRight, "AltRight"),
        ] {
            assert_eq!(key_code_to_dom(key), Some(expected));
        }
        assert_eq!(key_code_to_dom(KeyCode::F1), None);
        assert_eq!(key_code_to_dom(KeyCode::Escape), None);
    }
}
