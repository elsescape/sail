use gpui::{Svg, prelude::*, rgb, svg};

use crate::{assets::Icon, ui::theme};

const SIZE: f32 = 14.0;

/// Draws `icon` in `color`, at the size of the text around it.
pub fn icon(icon: Icon, color: u32) -> Svg {
    svg()
        .path(icon.path())
        .flex_none()
        .size(theme::scaled(SIZE))
        .text_color(rgb(color))
}
