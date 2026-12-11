//! The line below the panes: what the user can press.

use gpui::{Action, App, div, prelude::*, rgb};

use super::Session;
use crate::k8s::Change;
use crate::ui::{commands::*, detail::Mode, theme};

fn hints() -> [(&'static str, &'static str, Box<dyn Action>); 16] {
    [
        (":", "resource", SwitchResource.boxed_clone()),
        ("n", "namespace", SwitchNamespace.boxed_clone()),
        ("0", "all namespaces", AllNamespaces.boxed_clone()),
        ("/", "filter", StartFilter.boxed_clone()),
        ("⏎", "open", Confirm.boxed_clone()),
        ("esc", "back", Cancel.boxed_clone()),
        ("d", "describe", ShowDescribe.boxed_clone()),
        ("y", "yaml", ShowYaml.boxed_clone()),
        ("x", "decode", ShowDecoded.boxed_clone()),
        ("l", "logs", ToggleLogs.boxed_clone()),
        ("f", "zoom logs", ZoomLogs.boxed_clone()),
        ("r", "restart", Restart.boxed_clone()),
        ("s", "scale", Scale.boxed_clone()),
        ("⌃D", "delete", Delete.boxed_clone()),
        ("⌃K", "kill", Kill.boxed_clone()),
        ("⌘P", "commands", ShowCommands.boxed_clone()),
    ]
}

impl Session {
    pub(super) fn render_hints(&self, cx: &App) -> impl IntoElement + use<> {
        let detail = self.detail.read(cx);
        let resource = &self.view.resource;
        let hints = hints().into_iter().filter(|(keys, _, _)| match *keys {
            "x" => detail.supports(Mode::Decoded),
            "l" | "f" => resource.has_logs(),
            "r" => resource.can_change(Change::Restart),
            "s" => resource.can_change(Change::Scale(0)),
            "⌃K" => resource.can_change(Change::Kill),
            _ => true,
        });
        div()
            .flex_none()
            .h(theme::scaled(26.))
            .px_1()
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
                    .px_2()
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
