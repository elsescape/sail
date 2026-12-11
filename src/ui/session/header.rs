//! The lines above and below the panes: where the user is, and what they can press.

use gpui::{div, prelude::*, px, rgb};

use super::{Connection, Session};
use crate::ui::theme;

const HINTS: &[(&str, &str)] = &[
    (":", "resource"),
    ("n", "namespace"),
    ("0", "all namespaces"),
    ("/", "filter"),
    ("⏎", "open"),
    ("esc", "back"),
    ("d", "describe"),
    ("y", "yaml"),
    ("l", "logs"),
    ("⇥", "next pane"),
    ("⌘P", "commands"),
];

impl Session {
    pub(super) fn render_header(&self) -> impl IntoElement + use<> {
        let field = |label: &'static str, value: String| {
            div()
                .flex()
                .gap_1()
                .min_w_0()
                .child(div().flex_none().text_color(rgb(theme::MUTED)).child(label))
                .child(div().min_w_0().truncate().child(value))
        };
        let namespace = self.view.query.namespace.as_deref().unwrap_or("all");
        let (status, color) = match (&self.connection, &self.error) {
            (Connection::Connecting, _) => ("connecting", theme::YELLOW),
            (Connection::Failed(_), _) | (_, Some(_)) => ("error", theme::RED),
            _ if self.loading => ("loading", theme::YELLOW),
            _ => ("live", theme::GREEN),
        };
        div()
            .flex_none()
            .h(px(32.))
            .px_3()
            .flex()
            .items_center()
            .gap_5()
            .bg(rgb(theme::BACKGROUND))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(field("Context", self.context.clone()))
            .child(field("Namespace", namespace.to_string()))
            .child(div().flex_1())
            .child(div().flex_none().text_color(rgb(color)).child(status))
    }

    pub(super) fn render_hints() -> impl IntoElement + use<> {
        div()
            .flex_none()
            .h(px(26.))
            .px_3()
            .flex()
            .items_center()
            .gap_4()
            .overflow_hidden()
            .text_size(px(11.))
            .bg(rgb(theme::BACKGROUND))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .children(HINTS.iter().map(|(keys, label)| {
                div()
                    .flex_none()
                    .flex()
                    .gap_1()
                    .child(div().text_color(rgb(theme::ACCENT)).child(*keys))
                    .child(div().text_color(rgb(theme::MUTED)).child(*label))
            }))
    }
}
