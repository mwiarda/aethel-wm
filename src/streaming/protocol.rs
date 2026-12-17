//! Browser DataChannel JSON input schema and DOM-code → evdev whitelist.

use serde::Deserialize;

use crate::input::{PointerButton, RemoteInput};

pub const MAX_INPUT_MESSAGE_BYTES: usize = 4096;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum InputMessage {
    PointerMove { x: f64, y: f64 },
    PointerButton { button: String, pressed: bool },
    Wheel { dx: f64, dy: f64 },
    Key { code: String, pressed: bool },
}

/// Parse and validate one browser input JSON message. Invalid/unknown input
/// returns `None`; malformed data never panics.
pub fn parse_remote_input(bytes: &[u8]) -> Option<RemoteInput> {
    if bytes.is_empty() || bytes.len() > MAX_INPUT_MESSAGE_BYTES {
        return None;
    }
    let msg: InputMessage = serde_json::from_slice(bytes).ok()?;
    match msg {
        InputMessage::PointerMove { x, y } => {
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            Some(RemoteInput::PointerMove {
                x: x.clamp(0.0, 1.0),
                y: y.clamp(0.0, 1.0),
            })
        }
        InputMessage::PointerButton { button, pressed } => {
            let button = match button.as_str() {
                "left" => PointerButton::Left,
                "middle" => PointerButton::Middle,
                "right" => PointerButton::Right,
                _ => return None,
            };
            Some(RemoteInput::PointerButton { button, pressed })
        }
        InputMessage::Wheel { dx, dy } => {
            if !dx.is_finite() || !dy.is_finite() {
                return None;
            }
            Some(RemoteInput::Wheel {
                dx: dx.clamp(-10.0, 10.0),
                dy: dy.clamp(-10.0, 10.0),
            })
        }
        InputMessage::Key { code, pressed } => {
            let keycode = dom_code_to_smithay_keycode(&code)?;
            Some(RemoteInput::Key { keycode, pressed })
        }
    }
}

fn dom_code_to_evdev(code: &str) -> Option<u32> {
    let value = match code {
        "Escape" => 1,
        "Digit1" => 2,
        "Digit2" => 3,
        "Digit3" => 4,
        "Digit4" => 5,
        "Digit5" => 6,
        "Digit6" => 7,
        "Digit7" => 8,
        "Digit8" => 9,
        "Digit9" => 10,
        "Digit0" => 11,
        "Minus" => 12,
        "Equal" => 13,
        "Backspace" => 14,
        "Tab" => 15,
        "KeyQ" => 16,
        "KeyW" => 17,
        "KeyE" => 18,
        "KeyR" => 19,
        "KeyT" => 20,
        "KeyY" => 21,
        "KeyU" => 22,
        "KeyI" => 23,
        "KeyO" => 24,
        "KeyP" => 25,
        "BracketLeft" => 26,
        "BracketRight" => 27,
        "Enter" => 28,
        "ControlLeft" => 29,
        "KeyA" => 30,
        "KeyS" => 31,
        "KeyD" => 32,
        "KeyF" => 33,
        "KeyG" => 34,
        "KeyH" => 35,
        "KeyJ" => 36,
        "KeyK" => 37,
        "KeyL" => 38,
        "Semicolon" => 39,
        "Quote" => 40,
        "Backquote" => 41,
        "ShiftLeft" => 42,
        "Backslash" => 43,
        "KeyZ" => 44,
        "KeyX" => 45,
        "KeyC" => 46,
        "KeyV" => 47,
        "KeyB" => 48,
        "KeyN" => 49,
        "KeyM" => 50,
        "Comma" => 51,
        "Period" => 52,
        "Slash" => 53,
        "ShiftRight" => 54,
        "NumpadMultiply" => 55,
        "AltLeft" => 56,
        "Space" => 57,
        "CapsLock" => 58,
        "F1" => 59,
        "F2" => 60,
        "F3" => 61,
        "F4" => 62,
        "F5" => 63,
        "F6" => 64,
        "F7" => 65,
        "F8" => 66,
        "F9" => 67,
        "F10" => 68,
        "F11" => 87,
        "F12" => 88,
        "Numpad7" => 71,
        "Numpad8" => 72,
        "Numpad9" => 73,
        "NumpadSubtract" => 74,
        "Numpad4" => 75,
        "Numpad5" => 76,
        "Numpad6" => 77,
        "NumpadAdd" => 78,
        "Numpad1" => 79,
        "Numpad2" => 80,
        "Numpad3" => 81,
        "Numpad0" => 82,
        "NumpadDecimal" => 83,
        "IntlBackslash" => 86,
        "NumpadEnter" => 96,
        "ControlRight" => 97,
        "NumpadDivide" => 98,
        "AltRight" => 100,
        "Home" => 102,
        "ArrowUp" => 103,
        "PageUp" => 104,
        "ArrowLeft" => 105,
        "ArrowRight" => 106,
        "End" => 107,
        "ArrowDown" => 108,
        "PageDown" => 109,
        "Insert" => 110,
        "Delete" => 111,
        "MetaLeft" => 125,
        "MetaRight" => 126,
        _ => return None,
    };
    Some(value)
}

/// Smithay `KeyboardHandle::input` expects backend keycodes: evdev + 8.
fn dom_code_to_smithay_keycode(code: &str) -> Option<u32> {
    dom_code_to_evdev(code).map(|evdev| evdev + 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_validates_messages() {
        assert_eq!(
            parse_remote_input(br#"{"type":"pointer_move","x":2.0,"y":-1.0}"#),
            Some(RemoteInput::PointerMove { x: 1.0, y: 0.0 })
        );
        assert_eq!(
            parse_remote_input(br#"{"type":"pointer_button","button":"left","pressed":true}"#),
            Some(RemoteInput::PointerButton {
                button: PointerButton::Left,
                pressed: true
            })
        );
        assert_eq!(
            parse_remote_input(br#"{"type":"key","code":"KeyA","pressed":true}"#),
            Some(RemoteInput::Key {
                keycode: 30 + 8,
                pressed: true
            })
        );
        assert!(parse_remote_input(br#"{"type":"pointer_move","x":1e999,"y":0}"#).is_none());
        assert!(parse_remote_input(br#"{"type":"nope"}"#).is_none());
        assert!(parse_remote_input(br#"{"type":"key","code":"UnknownKey","pressed":true}"#).is_none());
        assert!(parse_remote_input(&vec![b'x'; MAX_INPUT_MESSAGE_BYTES + 1]).is_none());
    }
}
