//! Every action, its shortcut, and how it is listed in the command palette.

mod actions;
mod keymap;

use gpui::{Action, SharedString};

pub use self::{
    actions::*,
    keymap::{bind_keys, display_keys},
};
use crate::k8s::CATALOG;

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
        session("Find in text", &["cmd-f"], Find),
        session("Find next", &["cmd-g"], FindNext),
        session("Find previous", &["cmd-shift-g"], FindPrevious),
        session("Fold or unfold text", &["z"], ToggleFolds),
        session("Refresh", &["cmd-r", "ctrl-r"], Refresh),
        session("Show describe", &["d"], ShowDescribe),
        session("Show events", &["v"], ShowEvents),
        session("Toggle YAML", &["y"], ToggleYaml),
        session("Toggle decoded secret", &["x"], ToggleDecoded),
        session("Edit YAML", &["e"], EditObject),
        session("Save edited YAML…", &["cmd-s"], SaveEdit),
        session("Toggle logs", &["l"], ToggleLogs),
        session("Zoom bottom pane", &[], ZoomBottom),
        // Pods have shells and workloads scale, so these can share a key.
        session("Open shell", &["s"], OpenShell),
        session("Switch between table and shell", &["ctrl-`"], SwitchToShell),
        session("Restart…", &["r"], Restart),
        session("Scale…", &["s"], Scale),
        session("Delete…", &["ctrl-d"], Delete),
        session("Kill pod…", &["ctrl-k"], Kill),
        session("Copy selected text, or name", &["cmd-c"], CopySelection),
        session("Copy name", &["c"], CopyName),
        session("Select all text", &["cmd-a"], SelectAll),
        session("Copy all text", &["cmd-shift-c"], CopyDetail),
        session("Sort by name", &["shift-n"], SortByName),
        session("Sort by age", &["shift-a"], SortByAge),
        session("Sort by status", &["shift-s"], SortByStatus),
        session("Reverse sort order", &["shift-r"], ReverseSort),
        session("Toggle wide columns", &["w"], ToggleWide),
        session("Collapse or expand explorer", &["cmd-b"], ToggleExplorer),
        session("Collapse or expand details", &["cmd-i"], ToggleDetail),
    ];
    commands.extend(CATALOG.iter().enumerate().map(|(ix, entry)| {
        session(
            &format!("Go to {}", entry.label),
            &[entry.keys],
            OpenCatalogEntry(ix),
        )
    }));
    commands.push(app("Zoom in", &["cmd-=", "cmd-+", "cmd-shift-="], ZoomIn));
    commands.push(app("Zoom out", &["cmd--"], ZoomOut));
    commands.push(app("Reset zoom", &["cmd-0"], ResetZoom));
    commands.push(app("Quit Sail", &["cmd-q"], Quit));
    commands
}
