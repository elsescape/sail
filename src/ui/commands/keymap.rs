use std::rc::Rc;

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate};

use super::*;
use crate::ui::components::{dialog, picker, text_input};

pub fn bind_keys(cx: &mut App) {
    text_input::bind_keys(cx);
    picker::bind_keys(cx);
    dialog::bind_keys(cx);

    let mut bindings = Vec::new();
    for command in commands() {
        for keys in command.keys {
            // Shortcuts with a modifier also work while the user is typing a filter.
            let typed = !keys.starts_with("cmd-") && !keys.starts_with("ctrl-");
            let context = if typed {
                command.context
            } else {
                WORKSPACE_CONTEXT
            };
            bindings.push(binding(keys, command.action.boxed_clone(), context, cx));
        }
    }
    for number in 1..=9 {
        let keys = format!("cmd-{number}");
        let action = Box::new(ActivateTab(number - 1));
        bindings.push(binding(&keys, action, WORKSPACE_CONTEXT, cx));
    }
    cx.bind_keys(bindings);

    let context = Some(SESSION_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("cmd-p", ShowCommands, Some(WORKSPACE_CONTEXT)),
        KeyBinding::new("cmd-shift-p", ShowCommands, Some(WORKSPACE_CONTEXT)),
        KeyBinding::new("enter", Confirm, context),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("down", SelectNext, context),
        KeyBinding::new("j", SelectNext, context),
        KeyBinding::new("up", SelectPrevious, context),
        KeyBinding::new("k", SelectPrevious, context),
        KeyBinding::new("g g", SelectFirst, context),
        KeyBinding::new("home", SelectFirst, context),
        KeyBinding::new("shift-g", SelectLast, context),
        KeyBinding::new("end", SelectLast, context),
        KeyBinding::new("pagedown", PageDown, context),
        KeyBinding::new("ctrl-f", PageDown, context),
        KeyBinding::new("pageup", PageUp, context),
        KeyBinding::new("ctrl-b", PageUp, context),
        KeyBinding::new("tab", FocusNextPane, context),
        KeyBinding::new("shift-tab", FocusPreviousPane, context),
    ]);
}

fn binding(keys: &str, action: Box<dyn Action>, context: &str, cx: &App) -> KeyBinding {
    let context = KeyBindingContextPredicate::parse(context)
        .map(Rc::new)
        .expect("contexts are valid identifiers");
    KeyBinding::load(keys, action, Some(context), false, None, cx)
        .expect("shortcuts are valid keystrokes")
}

/// Formats key binding syntax for people: `cmd-shift-p` becomes `⌘⇧P`.
pub fn display_keys(keys: &str) -> String {
    keys.split(' ')
        .map(display_keystroke)
        .collect::<Vec<_>>()
        .join(" ")
}

fn display_keystroke(keystroke: &str) -> String {
    // The key itself may be a hyphen, so the last character is never the separator.
    let separator = keystroke
        .char_indices()
        .next_back()
        .and_then(|(last, _)| keystroke[..last].rfind('-'));
    let (modifiers, key) = separator.map_or(("", keystroke), |at| {
        (&keystroke[..at], &keystroke[at + 1..])
    });
    let modifiers: String = modifiers
        .split('-')
        .map(|modifier| match modifier {
            "cmd" => "⌘",
            "shift" => "⇧",
            "ctrl" => "⌃",
            "alt" => "⌥",
            other => other,
        })
        .collect();
    if modifiers.is_empty() {
        return key.to_string();
    }
    let key = match key {
        "tab" => "⇥".to_string(),
        key => key.to_uppercase(),
    };
    modifiers + &key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn all_shortcuts_are_valid_and_unique(cx: &mut gpui::TestAppContext) {
        cx.update(bind_keys);
        let mut keys: Vec<_> = commands().into_iter().flat_map(|c| c.keys).collect();
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }

    #[test]
    fn displays_shortcuts() {
        assert_eq!(display_keys("cmd-shift-p"), "⌘⇧P");
        assert_eq!(display_keys("ctrl-tab"), "⌃⇥");
        assert_eq!(display_keys("g n"), "g n");
        assert_eq!(display_keys("cmd--"), "⌘-");
        assert_eq!(display_keys("cmd-="), "⌘=");
        assert_eq!(display_keys(":"), ":");
    }
}
