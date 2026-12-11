//! The keys of the editor.

use gpui::{Action, App, KeyBinding};

use super::motion::Motion;

pub const KEY_CONTEXT: &str = "TextEditor";

/// Moves the cursor, or the end of the selection.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = text_editor, no_json)]
pub struct MoveCursor {
    pub motion: Motion,
    pub select: bool,
}

#[derive(Clone, Copy, PartialEq, Action)]
#[action(namespace = text_editor, no_json)]
pub enum EditText {
    Newline,
    /// Deletes what is selected, or else up to where this leads.
    Delete(Motion),
    Indent,
    Outdent,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

/// Binds keys to motions, which select when shift is held too.
macro_rules! motions {
    ($($keys:literal $motion:ident)*) => {
        [$(
            KeyBinding::new(
                $keys,
                MoveCursor { motion: Motion::$motion, select: false },
                Some(KEY_CONTEXT),
            ),
            KeyBinding::new(
                concat!("shift-", $keys),
                MoveCursor { motion: Motion::$motion, select: true },
                Some(KEY_CONTEXT),
            ),
        )*]
    };
}

pub fn bind_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys(motions! {
        "left" Left
        "right" Right
        "up" Up
        "down" Down
        "pageup" PageUp
        "pagedown" PageDown
        "home" LineStart
        "end" LineEnd
        "alt-left" WordLeft
        "alt-right" WordRight
        "cmd-left" LineStart
        "cmd-right" LineEnd
        "cmd-up" Start
        "cmd-down" End
        "ctrl-b" Left
        "ctrl-f" Right
        "ctrl-p" Up
        "ctrl-n" Down
        "ctrl-a" LineStart
        "ctrl-e" LineEnd
    });
    let edits = [
        ("enter", EditText::Newline),
        ("shift-enter", EditText::Newline),
        ("backspace", EditText::Delete(Motion::Left)),
        ("shift-backspace", EditText::Delete(Motion::Left)),
        ("ctrl-h", EditText::Delete(Motion::Left)),
        ("delete", EditText::Delete(Motion::Right)),
        ("ctrl-d", EditText::Delete(Motion::Right)),
        ("alt-backspace", EditText::Delete(Motion::WordLeft)),
        ("alt-delete", EditText::Delete(Motion::WordRight)),
        ("cmd-backspace", EditText::Delete(Motion::LineStart)),
        ("ctrl-k", EditText::Delete(Motion::LineEnd)),
        ("tab", EditText::Indent),
        ("shift-tab", EditText::Outdent),
        ("cmd-x", EditText::Cut),
        ("cmd-c", EditText::Copy),
        ("cmd-v", EditText::Paste),
        ("cmd-a", EditText::SelectAll),
        ("cmd-z", EditText::Undo),
        ("cmd-shift-z", EditText::Redo),
    ];
    cx.bind_keys(edits.map(|(keys, edit)| KeyBinding::new(keys, edit, context)));
}
