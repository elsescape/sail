use std::ops::Range;

use gpui::{Context, HighlightStyle, MouseButton, SharedString, StyledText, div, prelude::*, rgb};

use super::{
    Syntax, TextView,
    highlight::{log_color, split_key, value_color},
    selection::Position,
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

impl TextView {
    pub(super) fn render_line(
        &self,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let line = &self.lines[ix];
        let selected = self
            .selection
            .map_or(0..0, |selection| selection.range_in_line(ix, line.len()));
        let text = StyledText::new(line.clone()).with_highlights(
            segments(color_spans(line, self.syntax), &selected)
                .into_iter()
                .map(|(range, color, selected)| {
                    let style = HighlightStyle {
                        color: Some(rgb(color).into()),
                        background_color: selected.then(|| rgb(theme::SELECTED).into()),
                        ..Default::default()
                    };
                    (range, style)
                }),
        );
        let position = {
            let layout = text.layout().clone();
            move |point| {
                let (Ok(offset) | Err(offset)) = layout.index_for_position(point);
                Position { line: ix, offset }
            }
        };
        let drag_position = position.clone();
        div()
            .id(ix)
            .h(theme::scaled(LINE_HEIGHT))
            .min_w_full()
            .px(theme::scaled(theme::GUTTER))
            .flex()
            .whitespace_nowrap()
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    let position = position(event.position);
                    if event.modifiers.shift {
                        this.extend_selection(position, cx);
                    } else {
                        this.start_selection(position, event.click_count, cx);
                    }
                }),
            )
            .on_mouse_move(
                cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                    if this.selecting && event.pressed_button == Some(MouseButton::Left) {
                        this.extend_selection(drag_position(event.position), cx);
                    }
                }),
            )
            .child(div().flex_none().child(text))
    }
}

/// Splits a line into spans of one color.
fn color_spans(line: &str, syntax: Syntax) -> Vec<(Range<usize>, u32)> {
    if syntax == Syntax::Logs {
        return vec![(0..line.len(), log_color(line))];
    }
    match split_key(line) {
        Some((key, value)) => vec![
            (0..key.len(), theme::ACCENT),
            (key.len()..line.len(), value_color(value)),
        ],
        None => vec![(0..line.len(), theme::TEXT)],
    }
}

/// Cuts spans where the selection starts and ends, and marks the selected parts.
fn segments(
    spans: Vec<(Range<usize>, u32)>,
    selected: &Range<usize>,
) -> Vec<(Range<usize>, u32, bool)> {
    let mut segments = Vec::new();
    for (span, color) in spans {
        let start = selected.start.clamp(span.start, span.end);
        let end = selected.end.clamp(span.start, span.end);
        segments.extend([
            (span.start..start, color, false),
            (start..end, color, true),
            (end..span.end, color, false),
        ]);
    }
    segments.retain(|(range, _, _)| !range.is_empty());
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_long_lines_at_character_boundaries() {
        let line = "é".repeat(MAX_LINE_CHARS + 5);
        assert_eq!(display_line(&line).chars().count(), MAX_LINE_CHARS);
    }

    #[test]
    fn selection_cuts_color_spans() {
        assert_eq!(
            segments(vec![(0..4, 1), (4..9, 2)], &(2..6)),
            [
                (0..2, 1, false),
                (2..4, 1, true),
                (4..6, 2, true),
                (6..9, 2, false)
            ]
        );
        assert_eq!(segments(vec![(0..4, 1)], &(0..0)), [(0..4, 1, false)]);
        assert!(segments(vec![(0..0, 1)], &(0..0)).is_empty());
    }
}
