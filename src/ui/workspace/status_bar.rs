//! The line at the bottom of the window.

use gpui::{Context, div, prelude::*, rgb};

use super::Workspace;
use crate::{
    assets::Icon,
    settings,
    ui::{
        commands::*,
        components::{icon_button, key_hint, tooltip},
        session::Hint,
        theme,
    },
};

/// Releases have the version of their tag.
const VERSION: &str = match option_env!("SAIL_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

impl Workspace {
    pub(super) fn render_status_bar(
        hints: Vec<Hint>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let zoom = settings::layout(cx).zoom;
        let hints = hints.into_iter().map(|(keys, label)| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .child(key_hint(keys))
                .child(label)
        });
        div()
            .flex_none()
            .h(theme::scaled(26.))
            .px(theme::scaled(theme::GUTTER))
            .flex()
            .items_center()
            .gap_2()
            .bg(rgb(theme::BACKGROUND))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .text_size(theme::scaled(11.))
            .text_color(rgb(theme::MUTED))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(theme::scaled(10.))
                    .children(hints),
            )
            .child(
                icon_button("shortcuts", Icon::Keyboard, theme::MUTED)
                    .tooltip(tooltip("Keyboard shortcuts", shortcut(&ShowShortcuts)))
                    .on_click(cx.listener(|this, _, window, cx| this.show_shortcuts(window, cx))),
            )
            .child(
                div()
                    .id("zoom")
                    .px_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|it| it.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT)))
                    .tooltip(tooltip("Reset zoom", shortcut(&ResetZoom)))
                    .on_click(cx.listener(|_, _, _, cx| {
                        settings::set_zoom(1.0, cx);
                        cx.refresh_windows();
                    }))
                    .child(format!("{:.0}%", zoom * 100.)),
            )
            .child(format!("Sail v{VERSION}"))
    }
}
