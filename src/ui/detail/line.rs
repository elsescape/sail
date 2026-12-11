use gpui::{SharedString, div, prelude::*, px, rgb};

use super::{
    Mode,
    highlight::{log_color, split_key, value_color},
};
use crate::ui::theme;

pub const LINE_HEIGHT: f32 = 18.0;
/// Longer lines are cut when shown, as shaping them would stall the frame.
const MAX_LINE_CHARS: usize = 2000;

pub fn display_line(line: &str) -> SharedString {
    let line = match line.char_indices().nth(MAX_LINE_CHARS) {
        Some((end, _)) => &line[..end],
        None => line,
    };
    line.replace('\t', "    ").into()
}

pub fn render_line(line: &SharedString, mode: Mode) -> impl IntoElement + use<> {
    let row = div().h(px(LINE_HEIGHT)).px_3().flex().whitespace_nowrap();
    if mode == Mode::Logs {
        return row
            .text_color(rgb(log_color(line)))
            .child(div().flex_none().child(line.clone()));
    }
    match split_key(line) {
        Some((key, value)) => row
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(theme::ACCENT))
                    .child(key.to_string()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(value_color(value)))
                    .child(value.to_string()),
            ),
        None => row.child(div().flex_none().child(line.clone())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_long_lines_at_character_boundaries() {
        let line = "é".repeat(MAX_LINE_CHARS + 5);
        assert_eq!(display_line(&line).chars().count(), MAX_LINE_CHARS);
    }
}
