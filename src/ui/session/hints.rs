//! The line below the panes: what the user can press.

use gpui::{Action, App, Window, div, prelude::*, rgb};

use super::Session;
use crate::k8s::Change;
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
        ("n", "namespace", SwitchNamespace.boxed_clone()),
        ("0", "all namespaces", AllNamespaces.boxed_clone()),
        ("/", "filter", StartFilter.boxed_clone()),
        ("⌘F", "find", Find.boxed_clone()),
        ("⏎", "open", Confirm.boxed_clone()),
        ("esc", "back", Cancel.boxed_clone()),
        ("d", "describe", ShowDescribe.boxed_clone()),
        ("v", "events", ShowEvents.boxed_clone()),
        ("y", "yaml", ToggleYaml.boxed_clone()),
        ("e", "edit", EditObject.boxed_clone()),
        ("x", "decode", ToggleDecoded.boxed_clone()),
        ("l", "logs", ToggleLogs.boxed_clone()),
        ("r", "restart", Restart.boxed_clone()),
        ("s", "shell", OpenShell.boxed_clone()),
        ("s", "scale", Scale.boxed_clone()),
        ("⌃D", "delete", Delete.boxed_clone()),
        ("⌃K", "kill", Kill.boxed_clone()),
        ("⌘P", "commands", ShowCommands.boxed_clone()),
    ]
}

impl Session {
    pub(super) fn render_hints(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let resource = &self.view.resource;
        let hints = if self.typing_in_shell(window, cx) {
            shell_hints()
        } else if self.is_editing(window, cx) {
            editor_hints()
        } else {
            hints()
        };
        let hints = hints.into_iter().filter(|(keys, label, _)| match *keys {
            "x" => resource.is_secret(),
            "l" => resource.has_logs(),
            "r" => resource.can_change(Change::Restart),
            "s" if *label == "shell" => resource.has_shell(),
            "s" => resource.can_change(Change::Scale(0)),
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
