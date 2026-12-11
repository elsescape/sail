//! Every action, its shortcut, and how it is listed in the command palette.

use std::rc::Rc;

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, SharedString, actions};

use super::{picker, text_input};
use crate::k8s::CATALOG;

pub use super::picker::{Cancel, Confirm, SelectNext, SelectPrevious};

actions!(
    workspace,
    [
        Quit,
        ShowCommands,
        NewTab,
        DuplicateTab,
        CloseTab,
        NextTab,
        PreviousTab,
        SwitchContext,
        SwitchResource,
        SwitchNamespace,
    ]
);

actions!(
    session,
    [
        AllNamespaces,
        StartFilter,
        Refresh,
        SelectFirst,
        SelectLast,
        PageDown,
        PageUp,
        FocusNextPane,
        FocusPreviousPane,
        ShowDescribe,
        ShowYaml,
        ShowLogs,
        ToggleWide,
        ToggleExplorer,
        ToggleDetail,
        SortByName,
        SortByAge,
        SortByStatus,
        ReverseSort,
        CopyName,
        CopyDetail,
    ]
);

/// Switches to the tab at this position.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = workspace, no_json)]
pub struct ActivateTab(pub usize);

/// Opens the resource at this position in the [`CATALOG`].
#[derive(Clone, PartialEq, Action)]
#[action(namespace = session, no_json)]
pub struct OpenCatalogEntry(pub usize);

pub const WORKSPACE_CONTEXT: &str = "Workspace";
pub const SESSION_CONTEXT: &str = "Session";

/// An action the user can find in the command palette.
pub struct Command {
    pub label: String,
    pub action: Box<dyn Action>,
    /// The shortcuts; the first one is shown to the user.
    keys: Vec<&'static str>,
    context: &'static str,
}

impl Command {
    pub fn shortcut(&self) -> SharedString {
        self.keys
            .first()
            .map_or_else(SharedString::default, |keys| display_keys(keys).into())
    }

    /// Whether the command acts on the current session.
    pub fn needs_session(&self) -> bool {
        self.context == SESSION_CONTEXT
    }
}

pub fn commands() -> Vec<Command> {
    fn app(label: &str, keys: &[&'static str], action: impl Action) -> Command {
        Command {
            label: label.into(),
            action: Box::new(action),
            keys: keys.to_vec(),
            context: WORKSPACE_CONTEXT,
        }
    }
    fn session(label: &str, keys: &[&'static str], action: impl Action) -> Command {
        Command {
            context: SESSION_CONTEXT,
            ..app(label, keys, action)
        }
    }

    let mut commands = vec![
        session("Switch resource…", &[":"], SwitchResource),
        session("Switch namespace…", &["n"], SwitchNamespace),
        session("Show all namespaces", &["0"], AllNamespaces),
        session("Switch cluster in this tab…", &["shift-c"], SwitchContext),
        app("New tab…", &["cmd-t"], NewTab),
        session("Duplicate tab", &["cmd-d"], DuplicateTab),
        session("Close tab", &["cmd-w"], CloseTab),
        session("Next tab", &["ctrl-tab", "cmd-}"], NextTab),
        session("Previous tab", &["ctrl-shift-tab", "cmd-{"], PreviousTab),
        session("Filter rows", &["/"], StartFilter),
        session("Refresh", &["r", "cmd-r"], Refresh),
        session("Show describe", &["d"], ShowDescribe),
        session("Show YAML", &["y"], ShowYaml),
        session("Show logs", &["l"], ShowLogs),
        session("Copy name", &["c", "cmd-c"], CopyName),
        session("Copy details", &["cmd-shift-c"], CopyDetail),
        session("Sort by name", &["shift-n"], SortByName),
        session("Sort by age", &["shift-a"], SortByAge),
        session("Sort by status", &["shift-s"], SortByStatus),
        session("Reverse sort order", &["shift-r"], ReverseSort),
        session("Toggle wide columns", &["w"], ToggleWide),
        session("Toggle explorer", &["cmd-b"], ToggleExplorer),
        session("Toggle details", &["cmd-i"], ToggleDetail),
    ];
    commands.extend(CATALOG.iter().enumerate().map(|(ix, entry)| {
        session(
            &format!("Go to {}", entry.label),
            &[entry.keys],
            OpenCatalogEntry(ix),
        )
    }));
    commands.push(app("Quit Sail", &["cmd-q"], Quit));
    commands
}

pub fn bind_keys(cx: &mut App) {
    text_input::bind_keys(cx);
    picker::bind_keys(cx);

    let mut bindings = Vec::new();
    for command in commands() {
        let context = KeyBindingContextPredicate::parse(command.context)
            .map(Rc::new)
            .expect("contexts are valid identifiers");
        for keys in command.keys {
            let binding = KeyBinding::load(
                keys,
                command.action.boxed_clone(),
                Some(context.clone()),
                false,
                None,
                cx,
            );
            bindings.push(binding.expect("shortcuts are valid keystrokes"));
        }
    }
    for number in 1..=9 {
        let context = KeyBindingContextPredicate::parse(WORKSPACE_CONTEXT)
            .map(Rc::new)
            .expect("contexts are valid identifiers");
        let keys = format!("cmd-{number}");
        let action = Box::new(ActivateTab(number - 1));
        let binding = KeyBinding::load(&keys, action, Some(context), false, None, cx);
        bindings.push(binding.expect("shortcuts are valid keystrokes"));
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

/// Formats key binding syntax for people: `cmd-shift-p` becomes `⌘⇧P`.
pub fn display_keys(keys: &str) -> String {
    keys.split(' ')
        .map(display_keystroke)
        .collect::<Vec<_>>()
        .join(" ")
}

fn display_keystroke(keystroke: &str) -> String {
    let mut parts = keystroke.split('-');
    let key = parts.next_back().unwrap_or_default();
    let modifiers: String = parts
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
        assert_eq!(display_keys(":"), ":");
    }
}
