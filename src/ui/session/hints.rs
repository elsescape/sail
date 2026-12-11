//! The line below the panes: what the user can press.

use gpui::{App, div, prelude::*, rgb};

use super::Session;
use crate::ui::{detail::Mode, theme};

const HINTS: &[(&str, &str)] = &[
    (":", "resource"),
    ("n", "namespace"),
    ("0", "all namespaces"),
    ("/", "filter"),
    ("⏎", "open"),
    ("esc", "back"),
    ("d", "describe"),
    ("y", "yaml"),
    ("x", "decode"),
    ("l", "logs"),
    ("⇥", "next pane"),
    ("⌘P", "commands"),
];

impl Session {
    pub(super) fn render_hints(&self, cx: &App) -> impl IntoElement + use<> {
        let detail = self.detail.read(cx);
        let hints = HINTS.iter().filter(|(keys, _)| match *keys {
            "x" => detail.supports(Mode::Decoded),
            "l" => self.view.resource.has_logs(),
            _ => true,
        });
        div()
            .flex_none()
            .h(theme::scaled(26.))
            .px_3()
            .flex()
            .items_center()
            .gap_4()
            .overflow_hidden()
            .font_family(theme::MONO)
            .text_size(theme::scaled(11.))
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
