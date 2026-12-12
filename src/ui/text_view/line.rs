use std::ops::Range;

use gpui::{
    Bounds, Context, HighlightStyle, MouseButton, SharedString, StyledText, canvas, div, fill,
    prelude::*, px, rgb, size,
};

use super::{
    Syntax, TextView,
    highlight::{klog_header_len, list_marker, log_color, split_key, timestamp_len, value_color},
    selection::Position,
};
use crate::{
    assets::Icon,
    ui::{components::icon, theme},
};

pub const LINE_HEIGHT: f32 = 18.0;
/// How many digits of line numbers there is always room for.
const MIN_DIGITS: u32 = 2;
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
        let mut marks = vec![Mark {
            range: selected,
            background: theme::SELECTED,
            color: None,
        }];
        if let Some(search) = &self.search {
            marks.extend(search.in_line(ix).map(|(range, is_current)| Mark {
                range,
                background: if is_current {
                    theme::YELLOW
                } else {
                    theme::MATCH
                },
                color: is_current.then_some(theme::BACKGROUND),
            }));
        }
        let text = StyledText::new(line.clone()).with_highlights(
            segments(color_spans(line, self.syntax), &marks)
                .into_iter()
                .map(|(range, color, background)| {
                    let style = HighlightStyle {
                        color: Some(rgb(color).into()),
                        background_color: background.map(|color| rgb(color).into()),
                        ..Default::default()
                    };
                    (range, style)
                }),
        );
        let cursor = self
            .editing
            .as_ref()
            .filter(|_| self.cursor().line == ix)
            .map(|editing| {
                let layout = text.layout().clone();
                let offset = self.cursor().offset;
                let focus_handle = editing.focus_handle.clone();
                let cursor_bounds = editing.cursor_bounds.clone();
                // Drawn after the text, as only then it is known where that is.
                canvas(
                    |_, _, _| (),
                    move |_, (), window, _| {
                        let Some(origin) = layout.position_for_index(offset) else {
                            return;
                        };
                        let bounds = Bounds::new(origin, size(px(2.), layout.line_height()));
                        cursor_bounds.set(Some(bounds));
                        if focus_handle.is_focused(window) {
                            window.paint_quad(fill(bounds, rgb(theme::ACCENT)));
                        }
                    },
                )
                .absolute()
                .size_full()
            });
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
            .relative()
            .h(theme::scaled(LINE_HEIGHT))
            .min_w_full()
            .pl(theme::scaled(self.gutter()))
            .pr(theme::scaled(theme::GUTTER))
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
            .children(cursor)
            .children(self.fold_note(ix).map(|note| {
                div()
                    .id("fold-note")
                    .flex_none()
                    .ml_2()
                    .px_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .bg(rgb(theme::HOVER))
                    .text_color(rgb(theme::MUTED))
                    .hover(|note| note.text_color(rgb(theme::TEXT)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_fold(ix, cx);
                        }),
                    )
                    .child(note)
            }))
            // Over the text, which scrolls below the numbers.
            .child(self.render_gutter(ix, cx))
    }

    /// How far the text is from the side.
    pub(super) fn gutter(&self) -> f32 {
        if !self.numbered {
            return theme::GUTTER;
        }
        let digits = (self.lines.len().max(1).ilog10() + 1).max(MIN_DIGITS);
        theme::GUTTER + digits as f32 * theme::MONO_ADVANCE + theme::GUTTER
    }

    /// What is before a line: its number, and the arrow that folds it.
    fn render_gutter(&self, line: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_current = self.editing.is_some() && self.cursor().line == line;
        let scrolled = self.scroll.0.borrow().base_handle.offset().x;
        div()
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .w(theme::scaled(self.gutter()))
            .flex()
            .justify_end()
            .when(self.numbered, |gutter| {
                let color = if is_current {
                    theme::TEXT
                } else {
                    theme::LINE_NUMBER
                };
                gutter
                    // Stays where it is when the text scrolls sideways.
                    .left(-scrolled)
                    .bg(rgb(theme::PANEL))
                    .cursor_default()
                    .text_color(rgb(color))
                    .child((line + 1).to_string())
            })
            .child(
                div()
                    .flex_none()
                    .w(theme::scaled(theme::GUTTER))
                    .h_full()
                    .children(
                        self.folds
                            .can_fold(line)
                            .then(|| self.render_fold(line, cx)),
                    ),
            )
    }

    /// The arrow in the margin that folds a line.
    fn render_fold(&self, line: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let glyph = if self.folds.hidden(line).is_some() {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        div()
            .id("fold")
            .group("fold")
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            // Rather than on a click, so that it does not also select text.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_fold(line, cx);
                }),
            )
            .child(
                icon(glyph, theme::MUTED)
                    .size(theme::scaled(10.))
                    .group_hover("fold", |glyph| glyph.text_color(rgb(theme::TEXT))),
            )
    }

    /// What is shown after a line in place of those it hides.
    pub(super) fn fold_note(&self, line: usize) -> Option<SharedString> {
        let hidden = self.folds.hidden(line)?;
        Some(format!("⋯ {}", hidden.count()).into())
    }
}

/// Splits a line into spans of one color.
fn color_spans(line: &str, syntax: Syntax) -> Vec<(Range<usize>, u32)> {
    if syntax == Syntax::Logs {
        // That of `kubectl`, and then often one of the program's own.
        let mut start = timestamp_len(line);
        let color = log_color(&line[start..]);
        let rest = &line[start..];
        start += match klog_header_len(rest) {
            0 => timestamp_len(rest),
            header => header,
        };
        return vec![(0..start, theme::MUTED), (start..line.len(), color)];
    }
    let (marker, text) = line.split_at(list_marker(line));
    let start = marker.len();
    let mut spans = vec![(0..start, theme::MUTED)];
    match split_key(text) {
        Some((key, value)) => {
            let middle = start + key.len();
            spans.push((start..middle, theme::ACCENT));
            spans.push((middle..line.len(), value_color(value)));
        }
        // An item of a list, such as an argument of a command.
        None if start > 0 => spans.push((start..line.len(), value_color(text))),
        None => spans.push((start..line.len(), theme::TEXT)),
    }
    spans
}

/// A part of a line that stands out.
struct Mark {
    range: Range<usize>,
    background: u32,
    /// Replaces the color of the text.
    color: Option<u32>,
}

/// Cuts spans where marks start and end, and adds the background of the last mark on each.
fn segments(
    spans: Vec<(Range<usize>, u32)>,
    marks: &[Mark],
) -> Vec<(Range<usize>, u32, Option<u32>)> {
    let mut segments = Vec::new();
    for (span, color) in spans {
        let mut cuts = vec![span.start, span.end];
        cuts.extend(
            marks
                .iter()
                .flat_map(|mark| [mark.range.start, mark.range.end])
                .filter(|cut| span.contains(cut)),
        );
        cuts.sort_unstable();
        cuts.dedup();
        segments.extend(cuts.windows(2).map(|ends| {
            let mark = marks.iter().rfind(|mark| mark.range.contains(&ends[0]));
            let color = mark.and_then(|mark| mark.color).unwrap_or(color);
            (ends[0]..ends[1], color, mark.map(|mark| mark.background))
        }));
    }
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

    fn mark(range: Range<usize>, background: u32, color: Option<u32>) -> Mark {
        Mark {
            range,
            background,
            color,
        }
    }

    #[test]
    fn marks_cut_color_spans() {
        assert_eq!(
            segments(
                vec![(0..4, 1), (4..9, 2)],
                &[mark(2..6, 7, None), mark(5..6, 8, Some(9))]
            ),
            [
                (0..2, 1, None),
                (2..4, 1, Some(7)),
                (4..5, 2, Some(7)),
                (5..6, 9, Some(8)),
                (6..9, 2, None)
            ]
        );
        assert_eq!(
            segments(vec![(0..4, 1)], &[mark(0..0, 7, None)]),
            [(0..4, 1, None)]
        );
        assert!(segments(vec![(0..0, 1)], &[mark(0..0, 7, None)]).is_empty());
    }

    #[test]
    fn mutes_timestamps_of_logs() {
        let line = "2026-12-11T10:06:14.123456789Z 2026-12-11 10:06:14,123 ERROR oops";
        assert_eq!(
            color_spans(line, Syntax::Logs),
            [(0..55, theme::MUTED), (55..line.len(), theme::RED)]
        );
        assert_eq!(
            color_spans("E1211 10:06:14.000001  1 x.go:1] oops", Syntax::Logs),
            [(0..25, theme::MUTED), (25..37, theme::RED)]
        );
    }

    #[test]
    fn colors_lists() {
        assert_eq!(
            color_spans("  - name: web", Syntax::Fields),
            [
                (0..4, theme::MUTED),
                (4..9, theme::ACCENT),
                (9..13, theme::TEXT)
            ]
        );
        assert_eq!(
            color_spans("- \"a b\"", Syntax::Fields),
            [(0..2, theme::MUTED), (2..7, theme::GREEN)]
        );
    }
}
