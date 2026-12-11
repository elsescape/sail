use gpui::{Div, ElementId, SharedString, Stateful, div, prelude::*, rgb};

use super::icon;
use crate::{assets::Icon, ui::theme};

/// One of the things that a pane can show.
pub fn tab(
    id: impl Into<ElementId>,
    glyph: Icon,
    title: SharedString,
    selected: bool,
) -> Stateful<Div> {
    let color = if selected {
        theme::ACCENT
    } else {
        theme::MUTED
    };
    div()
        .id(id)
        .h(theme::scaled(22.))
        .min_w_0()
        .max_w(theme::scaled(220.))
        .px(theme::scaled(theme::TAB_PADDING))
        .flex()
        .items_center()
        .gap_2()
        .rounded_md()
        .cursor_pointer()
        .map(|tab| {
            if selected {
                tab.bg(rgb(theme::ELEVATED)).text_color(rgb(theme::TEXT))
            } else {
                tab.text_color(rgb(theme::MUTED))
                    .hover(|tab| tab.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT)))
            }
        })
        .child(icon(glyph, color))
        .child(div().min_w_0().truncate().child(title))
}
