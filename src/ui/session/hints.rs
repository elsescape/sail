//! The line below the panes: what the user can press.

use gpui::{Action, App, Window, div, prelude::*, rgb};

use super::{Pane, Session, bottom::BottomTab};
use crate::k8s::{Change, LogRange};
use crate::ui::{commands::*, theme};

type Hint = (&'static str, &'static str, Box<dyn Action>);

/// What works while typing in a shell.
fn shell_hints() -> Vec<Hint> {
    vec![
        ("⌃`", "back to table", SwitchToShell.boxed_clone()),
        ("⌘P", "commands", ShowCommands.boxed_clone()),
    ]
}

/// What works while editing.
fn editor_hints() -> Vec<Hint> {
    vec![
        ("⌘S", "save", SaveEdit.boxed_clone()),
        ("esc", "cancel", CloseEditor.boxed_clone()),
        ("⌘F", "find", Find.boxed_clone()),
        ("⌘P", "commands", ShowCommands.boxed_clone()),
    ]
}

fn hints() -> Vec<Hint> {
    vec![
        (":", "resource", SwitchResource.boxed_clone()),
        ("/", "filter", StartFilter.boxed_clone()),
        ("⏎", "open", Confirm.boxed_clone()),
        ("esc", "back", Cancel.boxed_clone()),
        ("d", "describe", ShowDescribe.boxed_clone()),
        ("v", "events", ShowEvents.boxed_clone()),
        ("y", "yaml", ToggleYaml.boxed_clone()),
        ("e", "edit", EditObject.boxed_clone()),
        ("x", "decode", ToggleDecoded.boxed_clone()),
        ("l", "logs", ToggleLogs.boxed_clone()),
        ("p", "previous", TogglePreviousLogs.boxed_clone()),
        ("s", "shell", OpenShell.boxed_clone()),
        ("a", "attach", Attach.boxed_clone()),
        ("s", "scale", Scale.boxed_clone()),
        ("r", "restart", Restart.boxed_clone()),
        ("c", "cordon", Cordon.boxed_clone()),
        ("u", "uncordon", Uncordon.boxed_clone()),
        ("r", "drain", Drain.boxed_clone()),
        ("t", "run now", Trigger.boxed_clone()),
        ("s", "suspend", Suspend.boxed_clone()),
        ("␣", "mark", ToggleMark.boxed_clone()),
        ("z", "replicasets", ShowReplicaSets.boxed_clone()),
        ("o", "node", ShowNode.boxed_clone()),
        ("u", "use", UseNamespace.boxed_clone()),
        ("⇧F", "forward", ForwardPort.boxed_clone()),
        ("⌃D", "delete", Delete.boxed_clone()),
        ("⌃K", "kill", Kill.boxed_clone()),
        ("?", "help", ShowCommands.boxed_clone()),
    ]
}

/// What works while reading text.
fn text_hints(is_logs: bool) -> Vec<Hint> {
    let mut hints: Vec<Hint> = vec![
        ("esc", "back", Cancel.boxed_clone()),
        ("/", "find", Find.boxed_clone()),
        ("n", "next match", FindNext.boxed_clone()),
        ("⇧N", "previous match", FindPrevious.boxed_clone()),
        ("c", "copy", CopyDetail.boxed_clone()),
        ("⇧Z", "fold", ToggleFolds.boxed_clone()),
    ];
    if is_logs {
        hints.pop();
        hints.extend(
            LogRange::ALL
                .iter()
                .zip(LOG_KEYS)
                .enumerate()
                .map(|(ix, (_, (key, label)))| -> Hint {
                    (key, label, Box::new(ShowLogRange(ix)))
                }),
        );
        hints.push(("⇧G", "follow", SelectLast.boxed_clone()));
        hints.push(("t", "timestamps", ToggleTimestamps.boxed_clone()));
    }
    hints.push(("?", "help", ShowCommands.boxed_clone()));
    hints
}

/// The keys of the ranges of logs.
const LOG_KEYS: [(&str, &str); LogRange::ALL.len()] = [
    ("0", "tail"),
    ("1", "head"),
    ("2", "1m"),
    ("3", "5m"),
    ("4", "15m"),
    ("5", "30m"),
    ("6", "1h"),
];

impl Session {
    pub(super) fn render_hints(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let resource = &self.view.resource;
        let hints = if self.typing_in_shell(window, cx) {
            shell_hints()
        } else if self.is_editing(window, cx) {
            editor_hints()
        } else if self.pane != Pane::Table {
            let is_logs = self.pane == Pane::Bottom && self.visible_tab() == Some(BottomTab::Logs);
            text_hints(is_logs)
        } else {
            hints()
        };
        let hints = hints.into_iter().filter(|(keys, label, _)| match *keys {
            "x" => resource.is_secret(),
            "l" | "p" => resource.has_logs(),
            "a" => resource.has_shell(),
            "z" => resource.qualified_name() == "deployments.apps",
            "o" => resource.qualified_name() == "pods",
            "c" | "u" | "r" if matches!(*label, "cordon" | "uncordon" | "drain") => {
                resource.can_change(Change::Cordon)
            }
            "t" => resource.can_change(Change::Trigger),
            "s" if *label == "suspend" => resource.can_change(Change::Trigger),
            "␣" => !resource.is_containers(),
            "u" => resource.qualified_name() == "namespaces",
            "r" => resource.can_change(Change::Restart),
            "s" if *label == "shell" => resource.has_shell(),
            "s" => resource.can_change(Change::Scale(0)),
            "⇧F" => resource.can_forward(),
            "⌃D" => resource.can_change(Change::Delete),
            "⌃K" => resource.can_change(Change::Kill),
            _ => true,
        });
        div()
            .flex_none()
            .h(theme::scaled(26.))
            .px(theme::scaled(theme::TAB_GUTTER))
            .flex()
            .items_center()
            .overflow_hidden()
            .font_family(theme::MONO)
            .text_size(theme::scaled(11.))
            .bg(rgb(theme::BACKGROUND))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .children(hints.map(|(keys, label, action)| {
                div()
                    .id(label)
                    .flex_none()
                    .h(theme::scaled(20.))
                    .px(theme::scaled(theme::TAB_PADDING))
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .text_color(rgb(theme::MUTED))
                    .hover(|hint| hint.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT)))
                    .on_click(move |_, window, cx| {
                        window.dispatch_action(action.boxed_clone(), cx);
                    })
                    .child(div().text_color(rgb(theme::ACCENT)).child(keys))
                    .child(label)
            }))
    }
}
