//! Browser HTML5 `navigator.getGamepads()` polling using `js_sys::Reflect`.

use js_sys::{Array, Function, Reflect};
use mp_runtime::GameApp;
use mp_runtime::gamepad::{GamepadAxis, GamepadButton, MAX_GAMEPADS};
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use web_sys::Window;

const BUTTON_MAP: [(u32, GamepadButton); 14] = [
    (0, GamepadButton::South),
    (1, GamepadButton::East),
    (2, GamepadButton::West),
    (3, GamepadButton::North),
    (4, GamepadButton::LeftBumper),
    (5, GamepadButton::RightBumper),
    (8, GamepadButton::Select),
    (9, GamepadButton::Start),
    (10, GamepadButton::LeftStick),
    (11, GamepadButton::RightStick),
    (12, GamepadButton::DPadUp),
    (13, GamepadButton::DPadDown),
    (14, GamepadButton::DPadLeft),
    (15, GamepadButton::DPadRight),
];

const STICK_AXES: [(u32, GamepadAxis); 4] = [
    (0, GamepadAxis::LeftX),
    (1, GamepadAxis::LeftY),
    (2, GamepadAxis::RightX),
    (3, GamepadAxis::RightY),
];

/// Poll up to [`MAX_GAMEPADS`] connected HTML5 gamepads and forward state to `app`.
pub(crate) fn poll_gamepads(window: &Window, app: &mut GameApp) {
    let Ok(navigator) = Reflect::get(window.as_ref(), &JsValue::from_str("navigator")) else {
        return;
    };
    if navigator.is_null() || navigator.is_undefined() {
        return;
    }
    let Ok(get_gamepads) = Reflect::get(&navigator, &JsValue::from_str("getGamepads")) else {
        return;
    };
    let Ok(func) = get_gamepads.dyn_into::<Function>() else {
        return;
    };
    let Ok(list_val) = func.call0(&navigator) else {
        return;
    };
    if list_val.is_null() || list_val.is_undefined() {
        return;
    }
    let list = Array::from(&list_val);
    for pad in 0..MAX_GAMEPADS {
        let entry = list.get(pad as u32);
        if entry.is_null() || entry.is_undefined() {
            app.on_gamepad_connected(pad, false);
            continue;
        }
        let connected = Reflect::get(&entry, &JsValue::from_str("connected"))
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !connected {
            app.on_gamepad_connected(pad, false);
            continue;
        }
        app.on_gamepad_connected(pad, true);

        if let Ok(buttons_val) = Reflect::get(&entry, &JsValue::from_str("buttons"))
            && !buttons_val.is_null()
            && !buttons_val.is_undefined()
        {
            let buttons = Array::from(&buttons_val);
            for (idx, button) in BUTTON_MAP {
                let b = buttons.get(idx);
                let pressed = !b.is_null()
                    && !b.is_undefined()
                    && Reflect::get(&b, &JsValue::from_str("pressed"))
                        .ok()
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                app.on_gamepad_button(pad, button, pressed);
            }
            for (idx, axis) in [
                (6u32, GamepadAxis::LeftTrigger),
                (7u32, GamepadAxis::RightTrigger),
            ] {
                let b = buttons.get(idx);
                let value = if b.is_null() || b.is_undefined() {
                    0.0
                } else {
                    Reflect::get(&b, &JsValue::from_str("value"))
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0) as f32
                };
                app.on_gamepad_axis(pad, axis, value);
            }
        }

        if let Ok(axes_val) = Reflect::get(&entry, &JsValue::from_str("axes"))
            && !axes_val.is_null()
            && !axes_val.is_undefined()
        {
            let axes = Array::from(&axes_val);
            for (idx, axis) in STICK_AXES {
                let value = axes.get(idx).as_f64().unwrap_or(0.0) as f32;
                app.on_gamepad_axis(pad, axis, value);
            }
        }
    }
}
