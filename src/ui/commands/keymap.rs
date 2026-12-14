use std::rc::Rc;

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate};

use super::*;
use crate::ui::{
    components::{dialog, menu, picker, text_input},
    terminal, text_view,
};

/// Shortcuts with a modifier that nevertheless mean something else while typing.
const NOT_WHILE_TYPING: [&str; 7] = [
    "ctrl-a",
    "ctrl-b",
    "ctrl-f",
    "ctrl-w",
    "ctrl-z",
    "ctrl-space",
    "ctrl-\\",
];
/// Where shortcuts work that shells and editors have their own use for.
const OUTSIDE_SHELLS: &str = "Workspace && !Terminal && !TextEditor";

pub fn bind_keys(cx: &mut App) {
    text_input::bind_keys(cx);
    picker::bind_keys(cx);
    dialog::bind_keys(cx);
    menu::bind_keys(cx);
    terminal::bind_keys(cx);
    text_view::bind_keys(cx);

    let mut bindings = Vec::new();
    let mut commands = commands();
    // Of those that apply, the last one wins.
    commands.sort_by_key(Command::is_special);
    for command in commands {
        for keys in command.keys {
            // Shortcuts with a modifier also work while the user is typing a filter.
            let typed = !keys.starts_with("cmd-") && !keys.starts_with("ctrl-")
                || NOT_WHILE_TYPING.contains(&keys);
            let context = if typed {
                command.context
            } else if is_for_shells(keys) {
                OUTSIDE_SHELLS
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
    for number in 1..=9 {
        let action = Box::new(OpenFavoriteNamespace(number - 1));
        // Before the rest, so that logs have their own use for numbers.
        bindings.insert(0, binding(&number.to_string(), action, SESSION_CONTEXT, cx));
    }
    cx.bind_keys(bindings);

    cx.bind_keys([
        KeyBinding::new("escape", Cancel, Some(text_view::EDITOR_CONTEXT)),
        KeyBinding::new("escape", Cancel, Some(PREFERENCES_CONTEXT)),
        KeyBinding::new("shift-enter", FindPrevious, Some(text_view::SEARCH_CONTEXT)),
    ]);
}

/// Whether programs in a shell need this shortcut more than Sail does.
///
/// Above all, that ⌃D ends a shell must never delete a pod.
fn is_for_shells(keys: &str) -> bool {
    keys.strip_prefix("ctrl-")
        .is_some_and(|key| matches!(key.as_bytes(), [key] if key.is_ascii_alphabetic()))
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
        .map(|keystroke| keystroke_caps(keystroke).concat())
        .collect::<Vec<_>>()
        .join(" ")
}

/// What is printed on each of the keys: `cmd-shift-p` becomes `⌘`, `⇧` and `P`.
pub fn key_caps(keys: &str) -> Vec<String> {
    keys.split(' ').flat_map(keystroke_caps).collect()
}

fn keystroke_caps(keystroke: &str) -> Vec<String> {
    // The key itself may be a hyphen, so the last character is never the separator.
    let separator = keystroke
        .char_indices()
        .next_back()
        .and_then(|(last, _)| keystroke[..last].rfind('-'));
    let (modifiers, key) = separator.map_or(("", keystroke), |at| {
        (&keystroke[..at], &keystroke[at + 1..])
    });
    let modifiers = modifiers.split('-').filter(|it| !it.is_empty());
    let mut caps: Vec<String> = modifiers
        .map(|modifier| match modifier {
            "cmd" => "⌘".into(),
            "shift" => "⇧".into(),
            "ctrl" => "⌃".into(),
            "alt" => "⌥".into(),
            other => other.into(),
        })
        .collect();
    caps.push(match key {
        "tab" => "⇥".into(),
        "enter" => "⏎".into(),
        "escape" => "esc".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "pageup" => "page up".into(),
        "pagedown" => "page down".into(),
        "space" => key.into(),
        _ if caps.is_empty() => key.into(),
        _ => key.to_uppercase(),
    });
    caps
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyContext, Keystroke};

    #[gpui::test]
    fn all_shortcuts_are_valid_and_unique(cx: &mut gpui::TestAppContext) {
        cx.update(bind_keys);
        let mut keys: Vec<_> = commands()
            .into_iter()
            .flat_map(|it| it.keys.into_iter().map(move |keys| (it.context, keys)))
            .collect();
        // Opens a shell in pods, scales workloads and suspends cron jobs; the others do something
        // else for nodes, and `r` and `s` also for Helm releases and Argo CD applications.
        for shared in ["s", "s", "s", "c", "u", "r", "r", "r"] {
            let first = keys
                .iter()
                .position(|key| *key == (SESSION_CONTEXT, shared));
            keys.remove(first.unwrap());
        }
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }

    #[gpui::test]
    fn shells_get_the_keys_they_need(cx: &mut gpui::TestAppContext) {
        cx.update(bind_keys);
        let is_bound = |keys: &'static str, cx: &mut gpui::TestAppContext| {
            let contexts = [WORKSPACE_CONTEXT, terminal::KEY_CONTEXT]
                .map(|context| KeyContext::parse(context).unwrap());
            let keys = [Keystroke::parse(keys).unwrap()];
            cx.update(|cx| {
                let keymap = cx.key_bindings();
                let (bindings, pending) = keymap.borrow().bindings_for_input(&keys, &contexts);
                pending || !bindings.is_empty()
            })
        };
        for keys in [
            "ctrl-c", "ctrl-d", "ctrl-k", "ctrl-r", "s", "enter", "escape",
        ] {
            assert!(!is_bound(keys, cx), "{keys}");
        }
        for keys in ["cmd-w", "cmd-p", "cmd-v", "ctrl-tab", "ctrl-`", "ctrl-~"] {
            assert!(is_bound(keys, cx), "{keys}");
        }
    }

    #[gpui::test]
    fn editors_never_change_the_cluster_by_accident(cx: &mut gpui::TestAppContext) {
        cx.update(bind_keys);
        let contexts = [WORKSPACE_CONTEXT, text_view::EDITOR_CONTEXT]
            .map(|context| KeyContext::parse(context).unwrap());
        for keys in ["ctrl-d", "ctrl-k"] {
            let keys = [Keystroke::parse(keys).unwrap()];
            cx.update(|cx| {
                let keymap = cx.key_bindings();
                let (bindings, _) = keymap.borrow().bindings_for_input(&keys, &contexts);
                let names: Vec<_> = bindings.iter().map(|it| it.action().name()).collect();
                assert_eq!(names, ["text_editor::EditText"]);
            });
        }
    }

    #[gpui::test]
    fn keys_depend_on_the_focused_pane(cx: &mut gpui::TestAppContext) {
        cx.update(bind_keys);
        let action = |keys: &'static str, context: &'static str, cx: &mut gpui::TestAppContext| {
            let contexts =
                [WORKSPACE_CONTEXT, context].map(|context| KeyContext::parse(context).unwrap());
            let keys = [Keystroke::parse(keys).unwrap()];
            cx.update(|cx| {
                let keymap = cx.key_bindings();
                let (bindings, pending) = keymap.borrow().bindings_for_input(&keys, &contexts);
                assert!(!pending);
                bindings[0].action().name()
            })
        };
        for (keys, context, name) in [
            ("n", "Session", "session::CopyNamespace"),
            ("n", "Session TextPane", "session::FindNext"),
            ("3", "Session", "session::OpenFavoriteNamespace"),
            ("3", "Session TextPane", "session::OpenFavoriteNamespace"),
            ("3", "Session TextPane LogsPane", "session::ShowLogRange"),
            ("0", "Session TextPane LogsPane", "session::ShowLogRange"),
            ("w", "Session", "session::WarpToNamespace"),
            ("w", "Session TextPane LogsPane", "session::ToggleWrap"),
            ("0", "Session", "session::AllNamespaces"),
            ("g", "Session", "session::SelectFirst"),
        ] {
            assert_eq!(action(keys, context, cx), name, "{keys} in {context}");
        }
    }

    #[test]
    fn displays_shortcuts() {
        assert_eq!(display_keys("cmd-shift-p"), "⌘⇧P");
        assert_eq!(key_caps("cmd-shift-p"), ["⌘", "⇧", "P"]);
        assert_eq!(key_caps("cmd--"), ["⌘", "-"]);
        assert_eq!(key_caps("escape"), ["esc"]);
        assert_eq!(display_keys("ctrl-tab"), "⌃⇥");
        assert_eq!(display_keys("g n"), "g n");
        assert_eq!(display_keys("cmd--"), "⌘-");
        assert_eq!(display_keys("cmd-="), "⌘=");
        assert_eq!(display_keys(":"), ":");
    }
}
