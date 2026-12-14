use std::ops::Range;

use gpui::{
    Bounds, Context, HighlightStyle, MouseButton, SharedString, StyledText, canvas, div, fill,
    prelude::*, px, rgb, size,
};

use unicode_width::UnicodeWidthChar;

use super::{
    Row, Syntax, TextView,
    highlight::{klog_header_len, list_marker, log_color, split_key, timestamp_len, value_color},
    selection::Position,
};
use crate::{
    assets::Icon,
    ui::{components::icon, theme},
};

pub fn line_height() -> f32 {
    18.0 * theme::mono_scale()
}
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

/// Splits a line into parts that are each at most `columns` wide, or one character.
pub fn wrap(line: &str, columns: usize) -> Vec<Range<usize>> {
    // No character is wider than its bytes.
    if line.len() <= columns {
        return std::iter::once(0..line.len()).collect::<Vec<_>>();
    }
    let mut parts = Vec::new();
    let (mut start, mut width) = (0, 0);
    for (ix, ch) in line.char_indices() {
        let advance = ch.width().unwrap_or(0);
        if width + advance > columns && ix > start {
            parts.push(start..ix);
            (start, width) = (ix, 0);
        }
        width += advance;
    }
    parts.push(start..line.len());
    parts
}

impl TextView {
    /// Renders a line, or the part of it on row `row_ix`.
    pub(super) fn render_row(
        &self,
        row_ix: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Row { line: ix, range } = self.rows[row_ix].clone();
        let line = &self.lines[ix];
        let (is_first, is_last) = (range.start == 0, range.end == line.len());
        let selected = self
            .selection
            .map_or(0..0, |selection| selection.range_in_line(ix, line.len()));
        let mut marks = vec![Mark {
            range: selected,
            background: theme::colors().selected,
            color: None,
        }];
        if let Some(search) = &self.search {
            marks.extend(search.in_line(ix).map(|(range, is_current)| Mark {
                range,
                background: if is_current {
                    theme::colors().yellow
                } else {
                    theme::colors().search_match
                },
                color: is_current.then_some(theme::colors().background),
            }));
        }
        let shown = if is_first && is_last {
            line.clone()
        } else {
            line[range.clone()].to_string().into()
        };
        let start = range.start;
        let mut spans = color_spans(line, self.syntax);
        // What came before the logs went on is of the past.
        if ix < self.faded_before {
            for (_, color) in &mut spans {
                *color = theme::fade(*color);
            }
        }
        let text = StyledText::new(shown).with_highlights(
            segments(spans, &marks)
                .into_iter()
                .filter_map(|(segment, color, background)| {
                    let from = segment.start.max(range.start);
                    let to = segment.end.min(range.end);
                    (from < to).then(|| (from - start..to - start, color, background))
                })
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
            .and_then(|editing| {
                let offset = self.cursor().offset.checked_sub(start)?;
                (offset < range.len() || is_last).then_some((editing, offset))
            })
            .map(|(editing, offset)| {
                let layout = text.layout().clone();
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
                            window.paint_quad(fill(bounds, rgb(theme::colors().accent)));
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
                Position {
                    line: ix,
                    offset: start + offset,
                }
            }
        };
        let drag_position = position.clone();
        div()
            .id(row_ix)
            .relative()
            .h(theme::scaled(line_height()))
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
            .children(self.fold_note(ix).filter(|_| is_last).map(|note| {
                div()
                    .id("fold-note")
                    .flex_none()
                    .ml_2()
                    .px_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .bg(rgb(theme::colors().hover))
                    .text_color(rgb(theme::colors().muted))
                    .hover(|note| note.text_color(rgb(theme::colors().text)))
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
            .child(self.render_gutter(ix, is_first, cx))
    }

    /// How far the text is from the side.
    pub(super) fn gutter(&self) -> f32 {
        if !self.numbered {
            return theme::GUTTER;
        }
        let digits = (self.lines.len().max(1).ilog10() + 1).max(MIN_DIGITS);
        theme::GUTTER + digits as f32 * theme::mono_advance() + theme::GUTTER
    }

    /// What is before a line: its number, and the arrow that folds it.
    /// Only the first row of a line has them.
    fn render_gutter(
        &self,
        line: usize,
        is_first: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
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
                    theme::colors().text
                } else {
                    theme::colors().line_number
                };
                gutter
                    // Stays where it is when the text scrolls sideways.
                    .left(-scrolled)
                    .bg(rgb(theme::colors().panel))
                    .cursor_default()
                    .text_color(rgb(color))
                    .when(is_first, |gutter| gutter.child((line + 1).to_string()))
            })
            .child(
                div()
                    .flex_none()
                    .w(theme::scaled(theme::GUTTER))
                    .h_full()
                    .children(
                        (is_first && self.folds.can_fold(line)).then(|| self.render_fold(line, cx)),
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
                icon(glyph, theme::colors().muted)
                    .size(theme::scaled(10.))
                    .group_hover("fold", |glyph| glyph.text_color(rgb(theme::colors().text))),
            )
    }

    /// What is shown after a line in place of those it hides.
    pub(super) fn fold_note(&self, line: usize) -> Option<SharedString> {
        let hidden = self.folds.hidden(line)?;
        Some(format!("⋯ {}", hidden.count()).into())
    }
}

/// Whether a line of logs is what Sail writes between them, such as where it reconnected.
pub(super) fn is_break(line: &str) -> bool {
    line.starts_with('─')
}

/// How long the `[pod/name/container] ` before the lines of several pods is, and a color that
/// tells this pod apart from the others.
fn pod_prefix(line: &str) -> (usize, u32) {
    let palette = theme::colors();
    let colors = [
        palette.accent,
        palette.teal,
        palette.purple,
        palette.pink,
        palette.orange,
    ];
    let Some(name) = line.strip_prefix("[pod/") else {
        return (0, theme::colors().muted);
    };
    let Some(end) = name.find("] ") else {
        return (0, theme::colors().muted);
    };
    let pod = name[..end]
        .rsplit_once('/')
        .map_or(&name[..end], |(pod, _)| pod);
    let hash = pod.bytes().fold(0u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(u32::from(byte))
    });
    (
        "[pod/".len() + end + 2,
        colors[hash as usize % colors.len()],
    )
}

/// Splits a line into spans of one color.
fn color_spans(line: &str, syntax: Syntax) -> Vec<(Range<usize>, u32)> {
    if syntax == Syntax::Logs {
        if is_break(line) {
            return vec![(0..line.len(), theme::colors().faint)];
        }
        let (pod, color) = pod_prefix(line);
        let mut spans = Vec::new();
        if pod > 0 {
            spans.push((0..pod, color));
        }
        // That of `kubectl`, and then often one of the program's own.
        let mut start = pod + timestamp_len(&line[pod..]);
        let color = log_color(&line[start..]);
        let rest = &line[start..];
        start += match klog_header_len(rest) {
            0 => timestamp_len(rest),
            header => header,
        };
        spans.extend([
            (pod..start, theme::colors().muted),
            (start..line.len(), color),
        ]);
        return spans;
    }
    let (marker, text) = line.split_at(list_marker(line));
    let start = marker.len();
    let mut spans = vec![(0..start, theme::colors().muted)];
    match split_key(text) {
        Some((key, value)) => {
            let middle = start + key.len();
            spans.push((start..middle, theme::colors().accent));
            spans.push((middle..line.len(), value_color(value)));
        }
        // An item of a list, such as an argument of a command.
        None if start > 0 => spans.push((start..line.len(), value_color(text))),
        None => spans.push((start..line.len(), theme::colors().text)),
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
    fn wraps_by_width() {
        assert_eq!(wrap("abcdefg", 3), [0..3, 3..6, 6..7]);
        assert_eq!(wrap("abc", 3), std::iter::once(0..3).collect::<Vec<_>>());
        assert_eq!(wrap("", 3), std::iter::once(0..0).collect::<Vec<_>>());
        // Each of these is two columns wide.
        assert_eq!(wrap("日本語", 4), [0..6, 6..9]);
        assert_eq!(wrap("日本", 1), [0..3, 3..6]);
    }

    #[test]
    fn mutes_timestamps_of_logs() {
        let line = "2026-12-11T10:06:14.123456789Z 2026-12-11 10:06:14,123 ERROR oops";
        assert_eq!(
            color_spans(line, Syntax::Logs),
            [
                (0..55, theme::colors().muted),
                (55..line.len(), theme::colors().red)
            ]
        );
        assert_eq!(
            color_spans("E1211 10:06:14.000001  1 x.go:1] oops", Syntax::Logs),
            [
                (0..25, theme::colors().muted),
                (25..37, theme::colors().red)
            ]
        );
    }

    #[test]
    fn fades_what_is_not_of_the_logs() {
        let line = "──── reconnected ────";
        assert_eq!(
            color_spans(line, Syntax::Logs),
            [(0..line.len(), theme::colors().faint)]
        );
    }

    #[test]
    fn colors_each_pod_of_its_own() {
        let line = "[pod/web-1/app] 2026-12-11T10:06:14Z ERROR oops";
        let (end, color) = pod_prefix(line);
        assert_eq!(&line[..end], "[pod/web-1/app] ");
        assert_eq!(
            color_spans(line, Syntax::Logs),
            [
                (0..16, color),
                (16..37, theme::colors().muted),
                (37..line.len(), theme::colors().red)
            ]
        );
        // Every container of a pod has the color of the pod.
        assert_eq!(pod_prefix("[pod/web-1/sidecar] x").1, color);
        assert_eq!(pod_prefix("[INFO] x"), (0, theme::colors().muted));
    }

    #[test]
    fn colors_lists() {
        assert_eq!(
            color_spans("  - name: web", Syntax::Fields),
            [
                (0..4, theme::colors().muted),
                (4..9, theme::colors().accent),
                (9..13, theme::colors().text)
            ]
        );
        assert_eq!(
            color_spans("- \"a b\"", Syntax::Fields),
            [(0..2, theme::colors().muted), (2..7, theme::colors().green)]
        );
    }
}
