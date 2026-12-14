use gpui::{Div, ElementId, Stateful, div, prelude::*, rgb, transparent_black};

use crate::ui::theme;

const BAR_WIDTH: f32 = 2.0;

/// A row of a sidebar, from side to side of it, with a bar at the start of the selected one.
pub fn nav_row(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w_full()
        .h(theme::scaled(28.))
        .border_l_2()
        // In line with what has no bar.
        .pl(theme::scaled(theme::GUTTER - BAR_WIDTH))
        .pr(theme::scaled(theme::GUTTER))
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .map(|row| {
            if selected {
                row.border_color(rgb(theme::colors().accent))
                    .bg(rgb(theme::colors().selected))
                    .text_color(rgb(theme::colors().text))
            } else {
                row.border_color(transparent_black())
                    .hover(|row| row.bg(rgb(theme::colors().hover)))
            }
        })
}
