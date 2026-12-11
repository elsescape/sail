use gpui::{SharedString, div, prelude::*, px, rgb};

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

pub fn render_line(line: &SharedString, highlight: bool) -> impl IntoElement + use<> {
    let row = div().h(px(LINE_HEIGHT)).px_3().flex().whitespace_nowrap();
    match split_key(line).filter(|_| highlight) {
        Some((key, value)) => row
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(theme::ACCENT))
                    .child(key.to_string()),
            )
            .child(div().flex_none().child(value.to_string())),
        None => row.child(div().flex_none().child(line.clone())),
    }
}

/// Splits a `key: value` line after the colon.
fn split_key(line: &str) -> Option<(&str, &str)> {
    let colon = line
        .match_indices(':')
        .map(|(ix, _)| ix)
        .find(|ix| matches!(line.as_bytes().get(ix + 1), None | Some(b' ')))?;
    let key = line[..colon].trim_start_matches([' ', '-']);
    let is_key = !key.is_empty()
        && key
            .chars()
            .all(|ch| ch.is_alphanumeric() || " -_./()".contains(ch));
    is_key.then(|| line.split_at(colon + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_keys_from_values() {
        assert_eq!(split_key("Name:  web"), Some(("Name:", "  web")));
        assert_eq!(split_key("  - image: a:b"), Some(("  - image:", " a:b")));
        assert_eq!(split_key("spec:"), Some(("spec:", "")));
        assert_eq!(split_key("  http://host:80"), None);
        assert_eq!(split_key("  \"quoted\": 1"), None);
    }

    #[test]
    fn cuts_long_lines_at_character_boundaries() {
        let line = "é".repeat(MAX_LINE_CHARS + 5);
        assert_eq!(display_line(&line).chars().count(), MAX_LINE_CHARS);
    }
}
