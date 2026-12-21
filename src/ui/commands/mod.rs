//! Every action, its shortcut, and how it is listed in the command palette.

mod actions;
mod keymap;

use gpui::{Action, SharedString};

pub use self::{
    actions::*,
    keymap::{bind_keys, display_keys, key_caps},
};
use crate::k8s::{CATALOG, LogRange};

pub const WORKSPACE_CONTEXT: &str = "Workspace";
pub const SESSION_CONTEXT: &str = "Session";
/// Added while the details or the bottom pane are focused, where some keys mean something else.
pub const TEXT_CONTEXT: &str = "TextPane";
/// The preferences panel.
pub const PREFERENCES_CONTEXT: &str = "Preferences";
/// Added while the logs are focused.
pub const LOGS_CONTEXT: &str = "LogsPane";

/// What commands are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Window,
    Resources,
    Clusters,
    Table,
    Sorting,
    Views,
    Changes,
    Text,
    Logs,
}

impl Group {
    pub const ALL: [Self; 9] = [
        Self::Window,
        Self::Resources,
        Self::Clusters,
        Self::Table,
        Self::Sorting,
        Self::Views,
        Self::Changes,
        Self::Text,
        Self::Logs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Window => "Window & tabs",
            Self::Resources => "Resources",
            Self::Clusters => "Clusters & namespaces",
            Self::Table => "Table",
            Self::Sorting => "Sorting",
            Self::Views => "Panes & views",
            Self::Changes => "Actions",
            Self::Text => "Text",
            Self::Logs => "Logs",
        }
    }
}

/// An action that has a shortcut, or that the user can find in the command palette.
pub struct Command {
    pub label: String,
    pub action: Box<dyn Action>,
    /// The shortcuts; the first one is shown to the user.
    pub keys: Vec<&'static str>,
    pub group: Group,
    /// Whether the command palette has it, unlike what makes no sense to run from there.
    pub listed: bool,
    context: &'static str,
}

impl Command {
    pub fn shortcut(&self) -> SharedString {
        self.keys
            .first()
            .map_or_else(SharedString::default, |keys| display_keys(keys).into())
    }

    /// Whether the keys mean something else where this does not apply, and so are bound last.
    fn is_special(&self) -> bool {
        self.context == TEXT_CONTEXT || self.context == LOGS_CONTEXT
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

/// Every command, by group.
pub fn commands() -> Vec<Command> {
    fn app(label: &str, keys: &[&'static str], action: impl Action) -> Command {
        Command {
            label: label.into(),
            action: Box::new(action),
            keys: keys.to_vec(),
            group: Group::Window,
            listed: true,
            context: WORKSPACE_CONTEXT,
        }
    }
    fn within(context: &'static str, command: Command) -> Command {
        Command { context, ..command }
    }
    fn session(label: &str, keys: &[&'static str], action: impl Action) -> Command {
        within(SESSION_CONTEXT, app(label, keys, action))
    }
    fn text(label: &str, key: &'static str, action: impl Action) -> Command {
        within(TEXT_CONTEXT, app(label, &[key], action))
    }
    fn unlisted(command: Command) -> Command {
        Command {
            listed: false,
            ..command
        }
    }
    fn group(group: Group, commands: Vec<Command>) -> impl Iterator<Item = Command> {
        commands.into_iter().map(move |it| Command { group, ..it })
    }

    let mut commands = Vec::new();
    commands.extend(group(
        Group::Window,
        vec![
            unlisted(app(
                "Run a command…",
                &["cmd-p", "cmd-shift-p"],
                ShowCommands,
            )),
            app("Show keyboard shortcuts", &["cmd-/"], ShowShortcuts),
            // Only where it is not typed.
            unlisted(session("Show keyboard shortcuts", &["?"], ShowShortcuts)),
            app("Settings…", &["cmd-,"], ShowPreferences),
            app("New tab…", &["cmd-t"], NewTab),
            session("Duplicate tab", &["cmd-d"], DuplicateTab),
            session("Close tab", &["cmd-w"], CloseTab),
            session("Next tab", &["cmd-}", "ctrl-tab"], NextTab),
            session("Previous tab", &["cmd-{", "ctrl-shift-tab"], PreviousTab),
            session("Move tab to new window", &["cmd-shift-n"], DetachTab),
            session("Move tab to other window", &["cmd-shift-m"], AttachTab),
            session("Merge all windows", &[], MergeWindows),
            session("Collapse or expand explorer", &["cmd-b"], ToggleExplorer),
            session("Collapse or expand details", &["cmd-i"], ToggleDetail),
            session("Collapse or expand bottom pane", &["cmd-j"], ToggleBottom),
            app("Zoom in", &["cmd-=", "cmd-+", "cmd-shift-="], ZoomIn),
            app("Zoom out", &["cmd--"], ZoomOut),
            app("Reset zoom", &["cmd-0"], ResetZoom),
            app("Quit Sail", &["cmd-q"], Quit),
        ],
    ));
    commands.extend(group(
        Group::Resources,
        vec![session(
            "Switch resource…",
            &[":", "ctrl-a"],
            SwitchResource,
        )],
    ));
    commands.extend(CATALOG.iter().enumerate().map(|(ix, entry)| {
        let keys = [entry.keys];
        let keys = if entry.keys.is_empty() {
            &[][..]
        } else {
            &keys
        };
        let label = format!("Go to {} (:{})", entry.label, entry.alias);
        Command {
            group: Group::Resources,
            ..session(&label, keys, OpenCatalogEntry(ix))
        }
    }));
    commands.extend(group(
        Group::Clusters,
        vec![
            session("Switch cluster in this tab…", &[], SwitchContext),
            session("Switch namespace…", &["cmd-n"], SwitchNamespace),
            session("Connect through SSH host…", &[], ConnectThrough),
            session("Show all namespaces", &["0"], AllNamespaces),
            session("Filter by namespace", &["w"], WarpToNamespace),
            session("Use namespace", &["u"], UseNamespace),
            session(
                "Allow or block changes to this cluster",
                &[],
                ToggleReadOnly,
            ),
        ],
    ));
    commands.extend(group(
        Group::Table,
        vec![
            unlisted(session("Open selected row", &["enter"], Confirm)),
            unlisted(session("Back", &["escape", "q"], Cancel)),
            unlisted(session("Next row", &["down", "j"], SelectNext)),
            unlisted(session("Previous row", &["up", "k"], SelectPrevious)),
            unlisted(session("First row", &["g", "home"], SelectFirst)),
            unlisted(session("Last row", &["shift-g", "end"], SelectLast)),
            unlisted(session("Page down", &["pagedown", "ctrl-f"], PageDown)),
            unlisted(session("Page up", &["pageup", "ctrl-b"], PageUp)),
            session("Filter rows", &["/"], StartFilter),
            session("Show only what is in trouble", &["ctrl-z"], ToggleFaults),
            session("Mark row", &["space"], ToggleMark),
            session("Mark rows up to this one", &["ctrl-space"], MarkRange),
            session("Clear marks", &["ctrl-\\"], ClearMarks),
            session("Toggle wide columns", &["ctrl-w"], ToggleWide),
            session("Copy name", &["c"], CopyName),
            session("Copy namespace", &["n"], CopyNamespace),
            session("Refresh", &["cmd-r", "ctrl-r"], Refresh),
        ],
    ));
    commands.extend(group(
        Group::Sorting,
        vec![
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
        ],
    ));
    commands.extend(group(
        Group::Views,
        vec![
            session("Show describe", &["d"], ShowDescribe),
            session("Show events", &["v"], ShowEvents),
            session("Toggle YAML", &["y"], ToggleYaml),
            session("Toggle decoded secret", &["x"], ToggleDecoded),
            session("Toggle logs", &["l"], ToggleLogs),
            session("Toggle previous logs", &["p"], TogglePreviousLogs),
            session("Maximize or restore pane", &["m", "cmd-enter"], ZoomPane),
            session("Show forwarded ports", &["f"], ShowForwards),
            session("Previous view", &["["], PreviousView),
            session("Next view", &["]"], NextView),
            session("Last view", &["-"], LastView),
            session("Jump to owner", &["shift-j"], JumpToOwner),
            session("Show the node of a pod", &["o"], ShowNode),
            session("Show replica sets", &["z"], ShowReplicaSets),
        ],
    ));
    commands.extend(group(
        Group::Changes,
        vec![
            // Pods have shells, workloads scale and cron jobs are suspended, so these can share a key.
            // Likewise, some share keys with what does not apply to nodes, cron jobs and releases.
            session("Edit YAML", &["e"], EditObject),
            session("Save edited YAML…", &["cmd-s"], SaveEdit),
            session("Open shell", &["s"], OpenShell),
            session("Attach to container", &["a"], Attach),
            session("Switch between table and shell", &["ctrl-`"], SwitchToShell),
            session("Open terminal", &["ctrl-~"], OpenTerminal),
            session("Forward port…", &["shift-f"], ForwardPort),
            session("Restart…", &["r"], Restart),
            session("Scale…", &["s"], Scale),
            session("Delete…", &["ctrl-d"], Delete),
            session("Kill pod…", &["ctrl-k"], Kill),
            session("Cordon node…", &["c"], Cordon),
            session("Uncordon node…", &["u"], Uncordon),
            session("Drain node…", &["r"], Drain),
            session("Roll back Helm release…", &["r"], Rollback),
            session("Sync Argo CD application…", &["s"], SyncApp),
            session("Refresh Argo CD application…", &["r"], RefreshApp),
            session("Hard refresh Argo CD application…", &[], HardRefreshApp),
            session("Run cron job now…", &["t"], Trigger),
            session("Suspend or resume cron job…", &["s"], Suspend),
        ],
    ));
    commands.extend(group(
        Group::Text,
        vec![
            session("Find in text", &["cmd-f"], Find),
            session("Find next", &["cmd-g"], FindNext),
            session("Find previous", &["cmd-shift-g"], FindPrevious),
            session("Fold or unfold text", &["shift-z"], ToggleFolds),
            session("Copy selected text, or name", &["cmd-c"], CopySelection),
            session("Select all text", &["cmd-a"], SelectAll),
            session("Copy all text", &["cmd-shift-c"], CopyDetail),
            text("Next match", "n", FindNext),
            text("Previous match", "shift-n", FindPrevious),
            text("Copy text", "c", CopyDetail),
        ],
    ));
    const KEYS: [&str; LogRange::ALL.len()] = ["0", "1", "2", "3", "4", "5", "6"];
    let ranges = LogRange::ALL.iter().zip(KEYS).enumerate();
    let mut logs: Vec<_> = ranges
        .map(|(ix, (range, key))| {
            let label = format!("Show logs: {}", range.label());
            within(LOGS_CONTEXT, app(&label, &[key], ShowLogRange(ix)))
        })
        .collect();
    logs.push(within(
        LOGS_CONTEXT,
        app("Toggle timestamps of logs", &["t"], ToggleTimestamps),
    ));
    logs.push(within(
        LOGS_CONTEXT,
        app("Wrap long lines of logs", &["w"], ToggleWrap),
    ));
    commands.extend(group(Group::Logs, logs));
    commands
}
