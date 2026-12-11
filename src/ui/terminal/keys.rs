//! What keys send to the program.

use alacritty_terminal::term::TermMode;
use gpui::{Keystroke, Modifiers};

/// The bytes for a key that does more than type text.
pub fn to_bytes(keystroke: &Keystroke, mode: TermMode) -> Option<Vec<u8>> {
    let modifiers = &keystroke.modifiers;
    let key = keystroke.key.as_str();
    if modifiers.platform {
        // As in other text fields of macOS: to the ends of the line, and delete it.
        return match key {
            "left" => Some(vec![0x01]),
            "right" => Some(vec![0x05]),
            "backspace" => Some(vec![0x15]),
            _ => None,
        };
    }
    if modifiers.control
        && let Some(byte) = control_byte(key)
    {
        return Some(if modifiers.alt {
            vec![0x1b, byte]
        } else {
            vec![byte]
        });
    }
    let text = match key {
        "enter" if modifiers.alt => "\x1b\r".into(),
        "enter" => "\r".into(),
        "tab" if modifiers.shift => "\x1b[Z".into(),
        "tab" => "\t".into(),
        "escape" => "\x1b".into(),
        "backspace" if modifiers.alt => "\x1b\x7f".into(),
        "backspace" => "\x7f".into(),
        // By word, as shells understand it.
        "left" if modifiers.alt => "\x1bb".into(),
        "right" if modifiers.alt => "\x1bf".into(),
        _ => function_key(key, modifiers, mode.contains(TermMode::APP_CURSOR))?,
    };
    Some(text.into_bytes())
}

fn control_byte(key: &str) -> Option<u8> {
    Some(match key {
        "space" | "@" | "2" => 0,
        "[" => 0x1b,
        "\\" => 0x1c,
        "]" => 0x1d,
        "^" | "6" => 0x1e,
        "_" | "-" | "/" => 0x1f,
        key => match key.as_bytes() {
            [letter] if letter.is_ascii_alphabetic() => letter & 0x1f,
            _ => return None,
        },
    })
}

fn function_key(key: &str, modifiers: &Modifiers, app_cursor: bool) -> Option<String> {
    let modifier = 1
        + u8::from(modifiers.shift)
        + 2 * u8::from(modifiers.alt)
        + 4 * u8::from(modifiers.control);
    let letter = |letter: char, app: bool| match (modifier, app) {
        (1, true) => format!("\x1bO{letter}"),
        (1, false) => format!("\x1b[{letter}"),
        _ => format!("\x1b[1;{modifier}{letter}"),
    };
    let number = |number: u8| match modifier {
        1 => format!("\x1b[{number}~"),
        _ => format!("\x1b[{number};{modifier}~"),
    };
    Some(match key {
        "up" => letter('A', app_cursor),
        "down" => letter('B', app_cursor),
        "right" => letter('C', app_cursor),
        "left" => letter('D', app_cursor),
        "home" => letter('H', app_cursor),
        "end" => letter('F', app_cursor),
        "f1" => letter('P', true),
        "f2" => letter('Q', true),
        "f3" => letter('R', true),
        "f4" => letter('S', true),
        "insert" => number(2),
        "delete" => number(3),
        "pageup" => number(5),
        "pagedown" => number(6),
        "f5" => number(15),
        "f6" => number(17),
        "f7" => number(18),
        "f8" => number(19),
        "f9" => number(20),
        "f10" => number(21),
        "f11" => number(23),
        "f12" => number(24),
        _ => return None,
    })
}

/// The up or down arrow.
pub fn arrow(up: bool, mode: TermMode) -> Vec<u8> {
    let keys = match (up, mode.contains(TermMode::APP_CURSOR)) {
        (true, true) => "\x1bOA",
        (true, false) => "\x1b[A",
        (false, true) => "\x1bOB",
        (false, false) => "\x1b[B",
    };
    keys.into()
}

/// What pasting `text` sends. A `bracketed` paste is not run before the user presses enter.
pub fn pasted(text: &str, bracketed: bool) -> Vec<u8> {
    // Could end the brackets early, or press keys.
    let text = text.replace('\x1b', "");
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(keys: &'static str, mode: TermMode) -> Option<String> {
        let bytes = to_bytes(&Keystroke::parse(keys).unwrap(), mode)?;
        Some(String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn keys_send_what_programs_expect() {
        let none = TermMode::NONE;
        for (keys, expected) in [
            ("enter", "\r"),
            ("shift-tab", "\x1b[Z"),
            ("backspace", "\x7f"),
            ("escape", "\x1b"),
            ("ctrl-c", "\x03"),
            ("ctrl-d", "\x04"),
            ("ctrl-[", "\x1b"),
            ("ctrl-space", "\0"),
            ("up", "\x1b[A"),
            ("ctrl-right", "\x1b[1;5C"),
            ("alt-left", "\x1bb"),
            ("cmd-left", "\x01"),
            ("delete", "\x1b[3~"),
            ("f1", "\x1bOP"),
            ("f5", "\x1b[15~"),
        ] {
            assert_eq!(bytes(keys, none).as_deref(), Some(expected), "{keys}");
        }
        assert_eq!(bytes("up", TermMode::APP_CURSOR).unwrap(), "\x1bOA");
        // Text goes through the input method instead, and other shortcuts to the app.
        for keys in ["a", "shift-a", "alt-a", "space", "cmd-k"] {
            assert_eq!(bytes(keys, none), None, "{keys}");
        }
    }

    #[test]
    fn pasting_cannot_press_keys() {
        assert_eq!(pasted("a\nb\r\n", false), b"a\rb\r");
        assert_eq!(
            pasted("ls\x1b[201~\nrm", true),
            b"\x1b[200~ls[201~\nrm\x1b[201~"
        );
    }
}
