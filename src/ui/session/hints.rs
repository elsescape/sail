//! The line below the panes: what the user can press.

use gpui::{App, div, prelude::*, px, rgb};

use super::Session;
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
    pub(super) fn render_hints(&self, cx: &App) -> impl IntoElement + use<> {
        let has_logs = self.detail.read(cx).has_logs();
        let hints = HINTS
            .iter()
            .filter(move |(keys, _)| *keys != "l" || has_logs);
        div()
            .flex_none()
            .h(px(26.))
            .px_3()
            .flex()
            .items_center()
            .gap_4()
            .overflow_hidden()
            .font_family(theme::MONO)
            .text_size(px(11.))
            .bg(rgb(theme::BACKGROUND))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .children(hints.map(|(keys, label)| {
                div()
                    .flex_none()
                    .flex()
                    .gap_2()
                    .child(div().text_color(rgb(theme::ACCENT)).child(*keys))
                    .child(div().text_color(rgb(theme::MUTED)).child(*label))
            }))
    }
}
