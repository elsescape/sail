use gpui::{Svg, prelude::*, px, rgb, svg};

use crate::assets::Icon;

const SIZE: f32 = 14.0;

/// Draws `icon` in `color`, at the size of the text around it.
pub fn icon(icon: Icon, color: u32) -> Svg {
    svg()
        .path(icon.path())
        .flex_none()
        .size(px(SIZE))
        .text_color(rgb(color))
}
