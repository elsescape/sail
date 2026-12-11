//! Every action, its shortcut, and how it is listed in the command palette.

mod actions;
mod keymap;

use gpui::{Action, SharedString};

pub use self::{
    actions::*,
    keymap::{bind_keys, display_keys},
};
use crate::k8s::{CATALOG, LogRange};

pub const WORKSPACE_CONTEXT: &str = "Workspace";
pub const SESSION_CONTEXT: &str = "Session";
/// Added while the details or the bottom pane are focused, where some keys mean something else.
pub const TEXT_CONTEXT: &str = "TextPane";
/// Added while the logs are focused.
pub const LOGS_CONTEXT: &str = "LogsPane";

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
        self.context != WORKSPACE_CONTEXT
    }
}

/// The keys of an action, if it has any.
pub fn shortcut(action: &dyn Action) -> SharedString {
    let commands = commands();
    let command = commands
        .iter()
        .find(|command| command.action.partial_eq(action));
    command.map_or_else(SharedString::default, Command::shortcut)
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
    fn within(context: &'static str, command: Command) -> Command {
        Command { context, ..command }
    }
    fn session(label: &str, keys: &[&'static str], action: impl Action) -> Command {
        within(SESSION_CONTEXT, app(label, keys, action))
    }

    let mut commands = vec![
        session("Switch resource…", &[":", "ctrl-a"], SwitchResource),
        session("Switch namespace…", &["cmd-n"], SwitchNamespace),
        session("Show all namespaces", &["0"], AllNamespaces),
        session("Switch cluster in this tab…", &[], SwitchContext),
        app("New tab…", &["cmd-t"], NewTab),
        session("Duplicate tab", &["cmd-d"], DuplicateTab),
        session("Close tab", &["cmd-w"], CloseTab),
        session("Move tab to new window", &["cmd-shift-n"], DetachTab),
        session("Move tab to other window", &["cmd-shift-m"], AttachTab),
        session("Merge all windows", &[], MergeWindows),
        session("Next tab", &["ctrl-tab", "cmd-}"], NextTab),
        session("Previous tab", &["ctrl-shift-tab", "cmd-{"], PreviousTab),
        session("Filter rows", &["/"], StartFilter),
        session("Find in text", &["cmd-f"], Find),
        session("Show only what is in trouble", &["ctrl-z"], ToggleFaults),
        session("Previous view", &["["], PreviousView),
        session("Next view", &["]"], NextView),
        session("Last view", &["-"], LastView),
        session("Jump to owner", &["shift-j"], JumpToOwner),
        session("Show the node of a pod", &["o"], ShowNode),
        session("Show replica sets", &["z"], ShowReplicaSets),
        session("Warp to namespace", &["w"], WarpToNamespace),
        session("Use namespace", &["u"], UseNamespace),
        session("Find next", &["cmd-g"], FindNext),
        session("Find previous", &["cmd-shift-g"], FindPrevious),
        session("Fold or unfold text", &["shift-z"], ToggleFolds),
        session("Refresh", &["cmd-r", "ctrl-r"], Refresh),
        session("Show describe", &["d"], ShowDescribe),
        session("Show events", &["v"], ShowEvents),
        session("Toggle YAML", &["y"], ToggleYaml),
        session("Toggle decoded secret", &["x"], ToggleDecoded),
        session("Edit YAML", &["e"], EditObject),
        session("Save edited YAML…", &["cmd-s"], SaveEdit),
        session("Toggle logs", &["l"], ToggleLogs),
        session("Toggle previous logs", &["p"], TogglePreviousLogs),
        session("Zoom bottom pane", &[], ZoomBottom),
        // Pods have shells and workloads scale, so these can share a key.
        session("Open shell", &["s"], OpenShell),
        session("Attach to container", &["a"], Attach),
        session("Switch between table and shell", &["ctrl-`"], SwitchToShell),
        session("Forward port…", &["shift-f"], ForwardPort),
        session("Show forwarded ports", &["f"], ShowForwards),
        session("Restart…", &["r"], Restart),
        session("Scale…", &["s"], Scale),
        session("Delete…", &["ctrl-d"], Delete),
        session("Kill pod…", &["ctrl-k"], Kill),
        session("Mark row", &["space"], ToggleMark),
        session("Mark rows up to this one", &["ctrl-space"], MarkRange),
        session("Clear marks", &["ctrl-\\"], ClearMarks),
        session("Copy selected text, or name", &["cmd-c"], CopySelection),
        session("Copy name", &["c"], CopyName),
        // These share keys with what does not apply to nodes and cron jobs.
        session("Cordon node…", &["c"], Cordon),
        session("Uncordon node…", &["u"], Uncordon),
        session("Drain node…", &["r"], Drain),
        session("Run cron job now…", &["t"], Trigger),
        session("Suspend or resume cron job…", &["s"], Suspend),
        session("Copy namespace", &["n"], CopyNamespace),
        session("Select all text", &["cmd-a"], SelectAll),
        session("Copy all text", &["cmd-shift-c"], CopyDetail),
        session("Sort by name", &["shift-n"], SortByName),
        session("Sort by age", &["shift-a"], SortByAge),
        session("Sort by status", &["shift-s"], SortByStatus),
        session("Sort by namespace", &["shift-p"], SortByNamespace),
        session("Sort by readiness", &["shift-r"], SortByReady),
        session("Sort by restarts", &["shift-t"], SortByRestarts),
        session("Sort by IP", &["shift-i"], SortByIp),
        session("Sort by CPU", &["shift-c"], SortByCpu),
        session("Sort by memory", &["shift-m"], SortByMemory),
        session("Reverse sort order", &[], ReverseSort),
        session("Toggle wide columns", &["ctrl-w"], ToggleWide),
        session("Collapse or expand explorer", &["cmd-b"], ToggleExplorer),
        session("Collapse or expand details", &["cmd-i"], ToggleDetail),
    ];
    commands.extend(CATALOG.iter().enumerate().map(|(ix, entry)| {
        let keys = [entry.keys];
        let keys = if entry.keys.is_empty() {
            &[][..]
        } else {
            &keys
        };
        let label = format!("Go to {} (:{})", entry.label, entry.alias);
        session(&label, keys, OpenCatalogEntry(ix))
    }));
    // Last, as they come before the others where they apply.
    let text = |label: &str, key, action: Box<dyn Action>| Command {
        label: label.into(),
        action,
        keys: vec![key],
        context: TEXT_CONTEXT,
    };
    commands.push(text("Next match", "n", FindNext.boxed_clone()));
    commands.push(text(
        "Previous match",
        "shift-n",
        FindPrevious.boxed_clone(),
    ));
    commands.push(text("Copy text", "c", CopyDetail.boxed_clone()));
    const KEYS: [&str; LogRange::ALL.len()] = ["0", "1", "2", "3", "4", "5", "6"];
    commands.extend(
        LogRange::ALL
            .iter()
            .zip(KEYS)
            .enumerate()
            .map(|(ix, (range, key))| {
                let label = format!("Show logs: {}", range.label());
                within(LOGS_CONTEXT, app(&label, &[key], ShowLogRange(ix)))
            }),
    );
    commands.push(within(
        LOGS_CONTEXT,
        app("Toggle timestamps of logs", &["t"], ToggleTimestamps),
    ));
    commands.push(app("Zoom in", &["cmd-=", "cmd-+", "cmd-shift-="], ZoomIn));
    commands.push(app("Zoom out", &["cmd--"], ZoomOut));
    commands.push(app("Reset zoom", &["cmd-0"], ResetZoom));
    commands.push(app("Quit Sail", &["cmd-q"], Quit));
    commands
}
