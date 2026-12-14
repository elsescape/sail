use gpui::{Div, ElementId, Stateful, div, prelude::*, rgb};

use super::{icon, tooltip};
use crate::{
    assets::Icon,
    ui::{
        commands::{ZoomPane, shortcut},
        theme,
    },
};

const GROUP: &str = "icon-button";

/// The button that lets a pane fill the window, or gives the others room again.
pub fn zoom_button(zoomed: bool) -> Stateful<Div> {
    let (glyph, label) = if zoomed {
        (Icon::Minimize, "Restore")
    } else {
        (Icon::Maximize, "Maximize")
    };
    icon_button("zoom", glyph, theme::colors().muted).tooltip(tooltip(label, shortcut(&ZoomPane)))
}

/// A square button that lights up under the mouse.
pub fn icon_button(id: impl Into<ElementId>, glyph: Icon, color: u32) -> Stateful<Div> {
    div()
        .id(id)
        .group(GROUP)
        .flex_none()
        .size(theme::scaled(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .hover(|button| button.bg(rgb(theme::colors().hover)))
        .active(|button| button.bg(rgb(theme::colors().border)))
        .child(
            icon(glyph, color)
                .group_hover(GROUP, |glyph| glyph.text_color(rgb(theme::colors().text))),
        )
}
