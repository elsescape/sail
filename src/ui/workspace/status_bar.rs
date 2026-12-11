//! The line at the bottom of the window.

use gpui::{Context, div, prelude::*, rgb};

use super::Workspace;
use crate::{
    assets::Icon,
    settings,
    ui::{
        commands::*,
        components::{icon_button, tooltip},
        theme,
    },
};

/// Releases have the version of their tag.
const VERSION: &str = match option_env!("SAIL_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

impl Workspace {
    pub(super) fn render_status_bar(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let zoom = settings::layout(cx).zoom;
        div()
            .flex_none()
            .h(theme::scaled(26.))
            .px(theme::scaled(theme::GUTTER))
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .bg(rgb(theme::BACKGROUND))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .text_size(theme::scaled(11.))
            .text_color(rgb(theme::MUTED))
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
