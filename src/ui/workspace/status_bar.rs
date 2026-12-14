//! The line at the bottom of the window.

use gpui::{Context, div, prelude::*, rgb};

use super::{Workspace, preferences::Page};
use crate::{
    assets::Icon,
    settings,
    ui::{
        commands::*,
        components::{icon, icon_button, key_hint, tooltip},
        session::Hint,
        theme,
    },
    update::{self, VERSION},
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
            .bg(rgb(theme::colors().background))
            .border_t_1()
            .border_color(rgb(theme::colors().border))
            .text_size(theme::scaled(11.))
            .text_color(rgb(theme::colors().muted))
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
                icon_button("shortcuts", Icon::Keyboard, theme::colors().muted)
                    .tooltip(tooltip("Keyboard shortcuts", shortcut(&ShowShortcuts)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_preferences(Page::Shortcuts, window, cx)
                    })),
            )
            .child(
                div()
                    .id("zoom")
                    .px_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|it| {
                        it.bg(rgb(theme::colors().hover))
                            .text_color(rgb(theme::colors().text))
                    })
                    .tooltip(tooltip("Reset zoom", shortcut(&ResetZoom)))
                    .on_click(cx.listener(|_, _, _, cx| {
                        settings::set_zoom(1.0, cx);
                        cx.refresh_windows();
                    }))
                    .child(format!("{:.0}%", zoom * 100.)),
            )
            .children(update::newer(cx).map(|release| {
                div()
                    .id("update")
                    .px_1()
                    .rounded_md()
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .text_color(rgb(theme::colors().accent))
                    .hover(|it| it.bg(rgb(theme::colors().hover)))
                    .tooltip(tooltip("See what is new, and download it", ""))
                    .on_click(move |_, _, cx| cx.open_url(&release.url))
                    .child(icon(Icon::Download, theme::colors().accent))
                    .child(format!("Sail {} is out", release.version))
            }))
            .child(format!("Sail v{VERSION}"))
    }
}
