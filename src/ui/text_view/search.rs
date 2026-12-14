//! Finding text.

use std::ops::Range;

use gpui::{
    Context, Entity, FocusHandle, Focusable, MouseButton, ScrollStrategy, SharedString,
    Subscription, Window, div, point, prelude::*, px, rgb,
};

use super::{Syntax, TextView, line::line_height};
use crate::{
    assets::Icon,
    settings,
    ui::{
        commands::{Confirm, SelectNext, SelectPrevious},
        components::{
            icon, icon_button,
            text_input::{self, TextInput},
            tooltip,
        },
        theme,
    },
};

/// Where the user types what to find.
pub const KEY_CONTEXT: &str = "TextSearch";
/// How far a match is kept from the sides, in pixels.
const MARGIN: f32 = 40.0;

/// Where in the text something was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub line: usize,
    pub range: Range<usize>,
}

pub struct Search {
    input: Entity<TextInput>,
    matches: Vec<Match>,
    /// Position in `matches`.
    current: usize,
    /// What had the keyboard before.
    return_focus: Option<FocusHandle>,
    _subscription: Subscription,
}

impl Search {
    /// The matches in `line`, each with whether it is the current one.
    pub fn in_line(&self, line: usize) -> impl Iterator<Item = (Range<usize>, bool)> {
        let start = self.matches.partition_point(|found| found.line < line);
        self.matches[start..]
            .iter()
            .enumerate()
            .take_while(move |(_, found)| found.line == line)
            .map(move |(ix, found)| (found.range.clone(), start + ix == self.current))
    }

    /// Searches the lines from `first` on, which are new.
    pub fn find_more(&mut self, lines: &[SharedString], first: usize, cx: &gpui::App) {
        let found = find(&lines[first..], self.input.read(cx).text());
        self.matches.extend(found.into_iter().map(|found| Match {
            line: found.line + first,
            ..found
        }));
    }

    /// Forgets about the first `count` lines, which are gone.
    pub fn drop_lines(&mut self, count: usize) {
        let gone = self.matches.partition_point(|found| found.line < count);
        self.matches.drain(..gone);
        for found in &mut self.matches {
            found.line -= count;
        }
        self.current = self.current.saturating_sub(gone);
    }

    pub fn clear_matches(&mut self) {
        self.matches.clear();
        self.current = 0;
    }
}

impl TextView {
    /// Lets the user type what to find.
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = window.focused(cx);
        let search = self.search.get_or_insert_with(|| {
            let input = cx.new(|cx| TextInput::new("Find", cx));
            let subscription = cx.subscribe(&input, |this, _, _: &text_input::Changed, cx| {
                let near = this
                    .current_line()
                    .unwrap_or_else(|| this.first_line_on_screen(cx));
                this.find_matches(cx);
                this.go_to_match_after(near, cx);
            });
            Search {
                input,
                matches: Vec::new(),
                current: 0,
                return_focus: None,
                _subscription: subscription,
            }
        });
        let input = search.input.read(cx).focus_handle(cx);
        if focused.as_ref() != Some(&input) {
            search.return_focus = focused;
        }
        // What was found last is easy to replace.
        search.input.update(cx, TextInput::select_everything);
        window.focus(&input, cx);
        cx.notify();
    }

    /// Returns whether there was a search to close.
    pub fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(search) = self.search.take() else {
            return false;
        };
        let has_focus = search.input.focus_handle(cx).is_focused(window);
        if let Some(focus) = search.return_focus.filter(|_| has_focus) {
            window.focus(&focus, cx);
        }
        cx.notify();
        true
    }

    /// Whether the user is typing what to find.
    pub fn is_searching(&self, window: &Window, cx: &gpui::App) -> bool {
        self.search
            .as_ref()
            .is_some_and(|search| search.input.focus_handle(cx).is_focused(window))
    }

    pub fn has_search(&self) -> bool {
        self.search.is_some()
    }

    pub fn next_match(&mut self, cx: &mut Context<Self>) {
        self.step_match(1, cx);
    }

    pub fn previous_match(&mut self, cx: &mut Context<Self>) {
        self.step_match(-1, cx);
    }

    fn step_match(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(search) = &self.search else {
            return;
        };
        if let Ok(count @ 1..) = isize::try_from(search.matches.len()) {
            let next = (search.current as isize + step).rem_euclid(count);
            self.go_to_match(next as usize, cx);
        }
    }

    /// Searches the text there is now.
    pub(super) fn find_matches(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search.matches = find(&self.lines, search.input.read(cx).text());
            search.current = 0;
            cx.notify();
        }
    }

    /// Shows the match that matters most in new text, if there are any.
    pub(super) fn go_to_best_match(&mut self, cx: &mut Context<Self>) {
        let best = match self.syntax {
            Syntax::Fields => 0,
            Syntax::Logs => usize::MAX,
        };
        self.go_to_match_after(best, cx);
    }

    /// Shows the first match from `line` on, or else the last one.
    fn go_to_match_after(&mut self, line: usize, cx: &mut Context<Self>) {
        if let Some(search) = &self.search
            && let Some(last) = search.matches.len().checked_sub(1)
        {
            let ix = search.matches.partition_point(|found| found.line < line);
            self.go_to_match(ix.min(last), cx);
        } else {
            self.scroll_to_left();
        }
    }

    fn go_to_match(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else {
            return;
        };
        search.current = ix;
        let Match { line, range } = search.matches[ix].clone();
        self.folds.reveal(line);
        self.update_rows(cx);
        if let Some(row) = self.row_of(line, range.start) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        self.scroll_sideways_to(line, range, cx);
    }

    /// Brings part of a line on screen that may be too far to the right.
    pub(super) fn scroll_sideways_to(&self, line: usize, range: Range<usize>, cx: &gpui::App) {
        if self.columns().is_some() {
            // Nothing is past the right side.
            return;
        }
        let list = &self.scroll.0.borrow().base_handle;
        let zoom = settings::layout(cx).zoom;
        let x = |offset: usize| {
            let columns = self.lines[line][..offset].chars().count();
            (columns as f32 * theme::mono_advance() + self.gutter()) * zoom
        };
        // What covers the start of the lines.
        let covered = if self.numbered {
            self.gutter() * zoom
        } else {
            0.
        };
        let (start, end) = (x(range.start), x(range.end));
        let offset = list.offset();
        let width = f32::from(list.bounds().size.width);
        let left = -f32::from(offset.x);
        if start < left + covered || end > left + width {
            // Back to the start of the lines if that is enough.
            let left = if end + MARGIN <= width {
                0.
            } else {
                start - covered - MARGIN
            };
            list.set_offset(point(px(-left), offset.y));
        }
    }

    fn current_line(&self) -> Option<usize> {
        let search = self.search.as_ref()?;
        Some(search.matches.get(search.current)?.line)
    }

    /// The line at the top of the screen.
    fn first_line_on_screen(&self, cx: &gpui::App) -> usize {
        let row = self.rows.get(self.first_on_screen(cx));
        row.map_or(0, |row| row.line)
    }

    /// The row at the top of the screen.
    pub(super) fn first_on_screen(&self, cx: &gpui::App) -> usize {
        let scrolled = -f32::from(self.scroll.0.borrow().base_handle.offset().y);
        (scrolled / (line_height() * settings::layout(cx).zoom)) as usize
    }

    pub(super) fn render_search(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let search = self.search.as_ref()?;
        let count = search.matches.len();
        let is_idle = search.input.read(cx).text().is_empty() || self.lines.is_empty();
        let status: SharedString = if is_idle {
            "".into()
        } else if count == 0 {
            "No matches".into()
        } else {
            format!("{}/{count}", search.current + 1).into()
        };
        let button = |id, glyph, label: &'static str, keys: &'static str| {
            icon_button(id, glyph, theme::colors().muted)
                .tooltip(tooltip(label, keys))
                // Keeps the keyboard where it is.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        };
        let bar = div()
            .key_context(KEY_CONTEXT)
            .flex_none()
            .h(theme::scaled(theme::BAR_HEIGHT))
            .pl(theme::scaled(theme::GUTTER))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .bg(rgb(theme::colors().elevated))
            .on_action(cx.listener(|this, _: &Confirm, _, cx| this.next_match(cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.next_match(cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.previous_match(cx)))
            .child(icon(Icon::Search, theme::colors().accent).mr_1())
            .child(div().flex_1().min_w_0().child(search.input.clone()))
            .child(
                div()
                    .flex_none()
                    .px_1()
                    .text_size(theme::scaled(11.))
                    .text_color(rgb(if count == 0 {
                        theme::colors().red
                    } else {
                        theme::colors().muted
                    }))
                    .child(status),
            )
            .child(
                button("previous", Icon::ChevronUp, "Previous match", "⇧⏎")
                    .on_click(cx.listener(|this, _, _, cx| this.previous_match(cx))),
            )
            .child(
                button("next", Icon::ChevronDown, "Next match", "⏎")
                    .on_click(cx.listener(|this, _, _, cx| this.next_match(cx))),
            )
            .child(
                button("close-search", Icon::Close, "Close", "esc").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.close_search(window, cx);
                    },
                )),
            );
        Some(bar)
    }
}

/// Finds every occurrence of `query`. Case only matters if `query` has capitals.
fn find(lines: &[SharedString], query: &str) -> Vec<Match> {
    if query.is_empty() {
        return Vec::new();
    }
    let exact = query.contains(char::is_uppercase);
    let mut matches = Vec::new();
    for (line, text) in lines.iter().enumerate() {
        // Changes no offsets, unlike lowercasing all of Unicode.
        let text = if exact {
            text.to_string()
        } else {
            text.to_ascii_lowercase()
        };
        matches.extend(text.match_indices(query).map(|(start, found)| Match {
            line,
            range: start..start + found.len(),
        }));
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(query: &str) -> Vec<(usize, Range<usize>)> {
        let lines = ["Image: nginx", "", "é image-image"].map(SharedString::from);
        find(&lines, query)
            .into_iter()
            .map(|found| (found.line, found.range))
            .collect()
    }

    #[test]
    fn finds_every_occurrence() {
        assert_eq!(found("image"), [(0, 0..5), (2, 3..8), (2, 9..14)]);
        assert_eq!(found("Image"), [(0, 0..5)]);
        assert_eq!(found("é"), [(2, 0..2)]);
        assert!(found("").is_empty());
        assert!(found("missing").is_empty());
    }
}
