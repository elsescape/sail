//! How a change turned out, over the last rows.

use gpui::{Context, div, prelude::*, relative, rgb};

use super::Session;
use crate::{
    assets::Icon,
    ui::{
        components::{icon, icon_button, tooltip},
        theme,
    },
};

/// How far it is from the sides of the pane.
const MARGIN: f32 = 8.0;
/// How much of the rows it covers at most.
const MAX_HEIGHT: f32 = 0.5;

impl Session {
    pub(super) fn render_notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let notice = self.notice.as_ref()?;
        let (glyph, color) = if notice.is_error {
            (Icon::Alert, theme::colors().red)
        } else {
            (Icon::Check, theme::colors().green)
        };
        let close = icon_button("close-notice", Icon::Close, theme::colors().muted)
            .tooltip(tooltip("Dismiss", ""))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.notice = None;
                cx.notify();
            }));
        let card = div()
            .absolute()
            .left(theme::scaled(MARGIN))
            .right(theme::scaled(MARGIN))
            .bottom(theme::scaled(MARGIN))
            .max_h(relative(MAX_HEIGHT))
            .pl_2()
            .pr_1()
            .py_1()
            .flex()
            .flex_col()
            .rounded_md()
            .bg(rgb(theme::colors().elevated))
            .border_1()
            .border_color(rgb(theme::colors().border))
            .shadow_lg()
            // The rows below can still be scrolled.
            .block_mouse_except_scroll()
            .child(
                // Shrinks to fit, which lets the text scroll.
                div()
                    .min_h_0()
                    .flex()
                    .gap_2()
                    // As high as the button, so that they line up with a single line of text.
                    .child(
                        div()
                            .flex_none()
                            .h(theme::scaled(22.))
                            .flex()
                            .items_center()
                            .child(icon(glyph, color)),
                    )
                    .child(
                        div()
                            .id("notice")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .line_height(theme::scaled(22.))
                            // What kubectl said.
                            .font_family(theme::mono())
                            .text_size(theme::scaled(theme::mono_size()))
                            .text_color(rgb(color))
                            .child(notice.text.clone()),
                    )
                    .child(close),
            );
        Some(card)
    }
}
