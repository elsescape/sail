//! A scrollable block of text that can be selected and copied.

mod editing;
mod folds;
mod highlight;
mod line;
mod search;
mod selection;
mod view;

use std::{ops::Range, time::Duration};

use anyhow::Result;
use gpui::{
    App, ClipboardItem, Context, Pixels, ScrollStrategy, SharedString, Task,
    UniformListScrollHandle, point, px,
};

use self::{
    editing::Editing,
    folds::Folds,
    line::{display_line, line_height, wrap},
    search::Search,
    selection::{Position, Selection},
};
pub use self::{
    editing::{KEY_CONTEXT as EDITOR_CONTEXT, bind_keys},
    search::KEY_CONTEXT as SEARCH_CONTEXT,
    view::{copy_button, fold_button},
};
use crate::{k8s, settings, ui::theme};

/// How long a selected object has to rest before it is loaded, so that moving through a list stays
/// cheap.
pub const DEBOUNCE: Duration = Duration::from_millis(200);
/// How many lines of a growing text to keep.
const MAX_LINES: usize = 20_000;
/// How many more there may be before the oldest are dropped, as that is slow.
const SPARE_LINES: usize = 2_000;
/// How much of a growing text to keep when it gets to twice that, as lines may be long.
const MAX_BYTES: usize = 16 << 20;
/// How long the copy button confirms that it worked.
const COPIED_NOTICE: Duration = Duration::from_millis(1500);

/// How the text is colored, and which end of it usually matters.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    /// Lines of `key: value`, read from the top.
    Fields,
    /// Log lines, the newest of which are at the bottom.
    Logs,
}

/// A line, or the part of it that fits on one row when lines wrap.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    line: usize,
    /// Bytes of the line.
    range: Range<usize>,
}

enum Content {
    Empty,
    Loading,
    Text(String),
    Error(SharedString),
}

pub struct TextView {
    syntax: Syntax,
    /// Which end to show first.
    reads_from_top: bool,
    /// Whether lines have numbers.
    numbered: bool,
    content: Content,
    lines: Vec<SharedString>,
    /// The lines before this one, a break in logs, are faded.
    faded_before: usize,
    folds: Folds,
    /// What is on screen of the lines that are not folded away.
    rows: Vec<Row>,
    /// Position in `rows` of the widest one.
    longest: usize,
    /// Whether long lines go on in rows below, rather than past the right side.
    wraps: bool,
    /// How wide the text was when drawn last.
    width: Pixels,
    search: Option<Search>,
    /// Set if the text can be changed.
    editing: Option<Editing>,
    scroll: UniformListScrollHandle,
    /// Whether the end is about to be shown, but has not been drawn yet.
    going_to_end: bool,
    loading: Option<Task<()>>,
    selection: Option<Selection>,
    /// Whether the mouse button is held to select.
    selecting: bool,
    /// Set while the copy button shows that it worked.
    copied: Option<Task<()>>,
}

impl TextView {
    pub fn new(syntax: Syntax) -> Self {
        Self {
            syntax,
            reads_from_top: syntax == Syntax::Fields,
            numbered: false,
            content: Content::Empty,
            lines: Vec::new(),
            faded_before: 0,
            folds: Folds::default(),
            rows: Vec::new(),
            longest: 0,
            wraps: false,
            width: Pixels::ZERO,
            search: None,
            editing: None,
            scroll: UniformListScrollHandle::new(),
            going_to_end: false,
            loading: None,
            selection: None,
            selecting: false,
            copied: None,
        }
    }

    pub fn set_reads_from_top(&mut self, from_top: bool) {
        self.reads_from_top = from_top;
    }

    pub fn set_numbered(&mut self, numbered: bool) {
        self.numbered = numbered;
    }

    /// Shows the text that `fetch` resolves to, in place of what is being loaded now.
    pub fn load(
        &mut self,
        delay: Duration,
        fetch: impl Future<Output = Result<String>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.set_content(Content::Loading, cx);
        self.loading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let result = k8s::spawn(fetch).await;
            this.update(cx, |this, cx| this.show(result, cx)).ok();
        }));
    }

    /// Waits for the start of a growing text.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.loading = None;
        self.set_content(Content::Loading, cx);
    }

    /// Whether there is any text, other than an error.
    pub fn has_lines(&self) -> bool {
        matches!(&self.content, Content::Text(text) if !text.is_empty())
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.content, Content::Loading)
    }

    /// Adds whole lines, and keeps showing the end if that is on screen.
    pub fn append(&mut self, text: &str, cx: &mut Context<Self>) {
        let follows = self.is_at_end();
        let Content::Text(shown) = &mut self.content else {
            self.show(Ok(text.into()), cx);
            self.drop_old_lines();
            self.update_rows(cx);
            self.going_to_end = !self.reads_from_top;
            return;
        };
        shown.push_str(text);
        let first = self.lines.len();
        self.lines.extend(text.lines().map(display_line));
        self.find_break(first);
        if let Some(search) = &mut self.search {
            search.find_more(&self.lines, first, cx);
        }
        let dropped = self.drop_old_lines();
        if dropped == 0 && self.syntax == Syntax::Logs {
            // Only the new lines, as wrapping them all again would be slow.
            self.add_rows(first..self.lines.len());
            cx.notify();
        } else {
            self.update_rows(cx);
        }
        if follows {
            self.scroll_to(usize::MAX);
            self.going_to_end = true;
        } else if dropped > 0 {
            self.scroll_by(-isize::try_from(dropped).unwrap_or_default(), cx);
        }
    }

    /// Whether the end of the text is on screen, and nothing there is being selected.
    pub fn is_at_end(&self) -> bool {
        let list = &self.scroll.0.borrow().base_handle;
        let below = list.max_offset().y + list.offset().y;
        !self.selecting && (self.going_to_end || below <= px(line_height()))
    }

    /// Returns how many lines were dropped.
    fn drop_old_lines(&mut self) -> usize {
        let Content::Text(text) = &mut self.content else {
            return 0;
        };
        let mut dropped = 0;
        if self.lines.len() > MAX_LINES + SPARE_LINES {
            dropped = self.lines.len() - MAX_LINES;
        }
        if text.len() > 2 * MAX_BYTES {
            let excess = &text.as_bytes()[..text.len() - MAX_BYTES];
            dropped = dropped.max(excess.iter().filter(|&&byte| byte == b'\n').count());
        }
        let dropped = dropped.min(self.lines.len());
        if dropped == 0 {
            return 0;
        }
        self.lines.drain(..dropped);
        self.faded_before = self.faded_before.saturating_sub(dropped);
        if let Some((end, _)) = text.match_indices('\n').nth(dropped - 1) {
            text.drain(..=end);
        }
        if let Some(search) = &mut self.search {
            search.drop_lines(dropped);
        }
        self.selection = self.selection.map(|selection| {
            selection.map(|position| match position.line.checked_sub(dropped) {
                Some(line) => Position { line, ..position },
                None => Position { line: 0, offset: 0 },
            })
        });
        dropped
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.loading = None;
        self.set_content(Content::Empty, cx);
    }

    /// Shows that there is no text to show.
    pub fn show_error(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.set_content(Content::Error(error.into()), cx);
    }

    pub fn show(&mut self, result: Result<String>, cx: &mut Context<Self>) {
        match result {
            Err(error) => self.show_error(format!("{error:#}"), cx),
            Ok(text) => {
                let lines = text.lines().map(display_line).collect();
                self.set_content(Content::Text(text), cx);
                self.lines = lines;
                self.find_break(0);
                if self.syntax == Syntax::Fields {
                    self.folds = Folds::new(&self.lines);
                }
                self.update_rows(cx);
                self.scroll_to_left();
                self.scroll_to(if self.reads_from_top { 0 } else { usize::MAX });
                self.find_matches(cx);
                self.go_to_best_match(cx);
            }
        }
    }

    /// Fades what came before the last break in logs, looking from line `first` on.
    fn find_break(&mut self, first: usize) {
        if self.syntax != Syntax::Logs {
            return;
        }
        if let Some(found) = self.lines[first..]
            .iter()
            .rposition(|line| line::is_break(line))
        {
            self.faded_before = first + found;
        }
    }

    fn set_content(&mut self, content: Content, cx: &mut Context<Self>) {
        self.content = content;
        self.lines.clear();
        self.faded_before = 0;
        self.folds = Folds::default();
        self.rows.clear();
        if let Some(search) = &mut self.search {
            search.clear_matches();
        }
        self.selection = None;
        self.selecting = false;
        cx.notify();
    }

    fn text(&self) -> Option<&str> {
        match &self.content {
            Content::Text(text) => Some(text),
            Content::Error(error) => Some(error),
            Content::Empty | Content::Loading => None,
        }
    }

    /// Finds out which lines are on screen after folding.
    fn update_rows(&mut self, cx: &mut Context<Self>) {
        let lines = match self.syntax {
            Syntax::Fields if self.editing.is_none() => self.folds.visible(),
            _ => (0..self.lines.len()).collect(),
        };
        self.rows.clear();
        self.longest = 0;
        self.add_rows(lines);
        cx.notify();
    }

    /// Adds the rows of these lines after the others.
    fn add_rows(&mut self, lines: impl IntoIterator<Item = usize>) {
        let columns = self.columns();
        let mut longest = self.rows.get(self.longest).map(|row| self.row_width(row));
        for line in lines {
            let text = &self.lines[line];
            let ranges = match columns {
                Some(columns) => wrap(text, columns),
                None => std::iter::once(0..text.len()).collect::<Vec<_>>(),
            };
            for range in ranges {
                let row = Row { line, range };
                let width = self.row_width(&row);
                if longest.is_none_or(|longest| width >= longest) {
                    longest = Some(width);
                    self.longest = self.rows.len();
                }
                self.rows.push(row);
            }
        }
    }

    /// About how many characters wide a row is, for the widest one.
    fn row_width(&self, row: &Row) -> usize {
        let is_last = row.range.end == self.lines[row.line].len();
        let note = self.fold_note(row.line).filter(|_| is_last);
        row.range.len() + note.map_or(0, |note| note.len())
    }

    /// How many columns of characters fit in a row, if lines wrap.
    fn columns(&self) -> Option<usize> {
        let wraps = self.wraps && self.editing.is_none() && self.width > Pixels::ZERO;
        wraps.then_some(self.columns_in(self.width))
    }

    fn columns_in(&self, width: Pixels) -> usize {
        let room = f32::from(width) - self.gutter() - theme::GUTTER;
        (room / theme::mono_advance()).floor().max(1.) as usize
    }

    /// The row that a place in the text is in.
    fn row_of(&self, line: usize, offset: usize) -> Option<usize> {
        let after = self
            .rows
            .partition_point(|row| (row.line, row.range.start) <= (line, offset));
        let row = after.checked_sub(1)?;
        (self.rows[row].line == line).then_some(row)
    }

    pub fn wraps(&self) -> bool {
        self.wraps
    }

    /// Wraps long lines, or stops wrapping them.
    pub fn toggle_wrap(&mut self, cx: &mut Context<Self>) {
        self.wraps = !self.wraps;
        self.rewrap(cx);
    }

    /// Wraps lines to fit `width`, unzoomed, if that is new.
    pub(super) fn fit_to(&mut self, width: Pixels, cx: &mut Context<Self>) {
        let changes = self.columns_in(width) != self.columns_in(self.width);
        self.width = width;
        if self.wraps && changes {
            self.rewrap(cx);
        }
    }

    /// Splits lines into rows again, and keeps what was on screen there.
    fn rewrap(&mut self, cx: &mut Context<Self>) {
        let follows = self.is_at_end() && !self.rows.is_empty();
        let top = self.rows.get(self.first_on_screen(cx)).cloned();
        self.update_rows(cx);
        self.scroll_to_left();
        if follows && !self.reads_from_top {
            self.scroll_to(usize::MAX);
            self.going_to_end = true;
        } else if let Some(top) = top {
            let row = self.row_of(top.line, top.range.start).unwrap_or_default();
            self.scroll.scroll_to_item_strict(row, ScrollStrategy::Top);
        }
    }

    fn toggle_fold(&mut self, line: usize, cx: &mut Context<Self>) {
        self.folds.toggle(line);
        self.update_rows(cx);
    }

    /// Unfolds everything, or folds everything if nothing is.
    pub fn toggle_folds(&mut self, cx: &mut Context<Self>) {
        self.folds.toggle_all();
        self.update_rows(cx);
    }

    pub fn scroll_to(&self, row: usize) {
        let last = self.rows.len().saturating_sub(1);
        self.scroll
            .scroll_to_item_strict(row.min(last), ScrollStrategy::Top);
    }

    fn scroll_to_left(&self) {
        let list = &self.scroll.0.borrow().base_handle;
        list.set_offset(point(px(0.), list.offset().y));
    }

    pub fn scroll_by(&self, lines: isize, cx: &App) {
        let list = &self.scroll.0.borrow().base_handle;
        let mut offset = list.offset();
        let distance = line_height() * settings::layout(cx).zoom * lines as f32;
        offset.y = (offset.y - px(distance)).clamp(-list.max_offset().y, px(0.));
        list.set_offset(offset);
    }

    /// Starts selecting at `position`: by character, or by word or line on repeated clicks.
    fn start_selection(&mut self, position: Position, clicks: usize, cx: &mut Context<Self>) {
        let Some(position) = self.existing(position) else {
            return;
        };
        self.settle();
        self.selecting = clicks == 1;
        self.selection = Some(match clicks {
            1 => Selection::at(position),
            2 => Selection::word(&self.lines, position),
            _ => Selection::line(&self.lines, position.line),
        });
        cx.notify();
    }

    fn extend_selection(&mut self, position: Position, cx: &mut Context<Self>) {
        if let Some(position) = self.existing(position) {
            self.selection
                .get_or_insert(Selection::at(position))
                .extend_to(position);
            cx.notify();
        }
    }

    /// Moves a position from an earlier frame into the text there is now.
    fn existing(&self, position: Position) -> Option<Position> {
        let line = self.lines.get(position.line)?;
        Some(Position {
            offset: line.floor_char_boundary(position.offset),
            ..position
        })
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection = Some(Selection::all(&self.lines));
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        // The cursor has to stay somewhere.
        let cursor = Selection::at(self.cursor());
        self.selection = self.editing.is_some().then_some(cursor);
        cx.notify();
    }

    pub fn selected_text(&self) -> Option<String> {
        let selection = self.selection.filter(|selection| !selection.is_empty())?;
        Some(selection.text(&self.lines))
    }

    /// Copies everything, including what is cut off from long lines.
    pub fn copy_all(&mut self, cx: &mut Context<Self>) {
        let text = match self.text() {
            Some(_) if self.editing.is_some() => self.edited_text(),
            Some(text) => text.to_string(),
            None => return,
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_NOTICE).await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, prelude::*};

    #[gpui::test]
    fn selects_and_copies_text(cx: &mut TestAppContext) {
        let view = cx.new(|_| TextView::new(Syntax::Fields));
        view.update(cx, |view, cx| {
            view.show(Ok("Name: web\nPort: 80\n".into()), cx);
            let at = |line, offset| Position { line, offset };
            view.start_selection(at(0, 6), 1, cx);
            assert_eq!(view.selected_text(), None);
            // Past the end, as when the text changed while dragging.
            view.extend_selection(at(1, 99), cx);
            assert_eq!(view.selected_text().as_deref(), Some("web\nPort: 80"));

            view.copy_all(cx);
            view.show(Ok("Name: api".into()), cx);
            assert_eq!(view.selected_text(), None);
            view.start_selection(at(1, 0), 2, cx);
            assert_eq!(view.selected_text(), None);
        });
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some("Name: web\nPort: 80\n"));
    }

    #[gpui::test]
    fn grows_and_drops_old_lines(cx: &mut TestAppContext) {
        cx.update(settings::init);
        let (view, cx) = cx.add_window_view(|_, _| TextView::new(Syntax::Logs));
        view.update_in(cx, |view, window, cx| {
            view.start(cx);
            view.append("one web\n", cx);
            view.open_search(window, cx);
        });
        cx.simulate_input("web");
        view.update_in(cx, |view, _, cx| {
            view.append("two\nweb web\n", cx);
            let found = |view: &TextView, line| view.search.as_ref().unwrap().in_line(line).count();
            assert_eq!([found(view, 0), found(view, 2)], [1, 2]);
            view.start_selection(Position { line: 2, offset: 0 }, 2, cx);

            view.append(&"x\n".repeat(MAX_LINES + SPARE_LINES), cx);
            assert_eq!(view.lines.len(), MAX_LINES);
            assert_eq!(view.text().unwrap().lines().count(), MAX_LINES);
            assert_eq!(found(view, 0), 0);
            assert!(view.selection.unwrap().is_empty());
            // Whatever was current is gone, so there is nothing to go to.
            view.next_match(cx);

            view.append("web\n", cx);
            view.next_match(cx);
            assert_eq!(found(view, MAX_LINES), 1);

            // Few lines can be a lot too.
            let long = format!("{}\n", "y".repeat(MAX_BYTES / 4));
            (0..8).for_each(|_| view.append(&long, cx));
            assert!(view.text().unwrap().len() <= 2 * MAX_BYTES);
            assert_eq!(view.text().unwrap().lines().count(), view.lines.len());
            assert!(view.lines.len() < 8);
        });
    }

    fn shown_lines(view: &TextView) -> Vec<usize> {
        view.rows.iter().map(|row| row.line).collect()
    }

    #[gpui::test]
    fn wraps_long_lines(cx: &mut TestAppContext) {
        cx.update(settings::init);
        let (view, cx) = cx.add_window_view(|_, _| TextView::new(Syntax::Logs));
        view.update_in(cx, |view, _, cx| {
            view.start(cx);
            view.append("abcdef\nxy\n", cx);
            // Room for four characters.
            let width = theme::GUTTER * 2. + theme::mono_advance() * 4.5;
            view.fit_to(px(width), cx);
            assert_eq!(view.rows.len(), 2);

            view.toggle_wrap(cx);
            let ranges: Vec<_> = view
                .rows
                .iter()
                .map(|row| (row.line, row.range.clone()))
                .collect();
            assert_eq!(ranges, [(0, 0..4), (0, 4..6), (1, 0..2)]);
            assert_eq!(view.row_of(0, 5), Some(1));
            assert_eq!(view.row_of(1, 0), Some(2));

            view.append("ghijk\n", cx);
            assert_eq!(shown_lines(view), [0, 0, 1, 2, 2]);
            view.toggle_wrap(cx);
            assert_eq!(shown_lines(view), [0, 1, 2]);
        });
    }

    #[gpui::test]
    fn finds_what_is_folded(cx: &mut TestAppContext) {
        cx.update(settings::init);
        let (view, cx) = cx.add_window_view(|_, _| TextView::new(Syntax::Fields));
        view.update_in(cx, |view, window, cx| {
            view.show(Ok("spec:\n  node: n1\nstatus:\n  phase: web\n".into()), cx);
            view.toggle_folds(cx);
            assert_eq!(shown_lines(view), [0, 2]);
            view.open_search(window, cx);
            assert!(view.is_searching(window, cx));
        });
        cx.simulate_input("web");
        view.update_in(cx, |view, window, cx| {
            // Only what hides the match is unfolded.
            assert_eq!(shown_lines(view), [0, 2, 3]);
            let found: Vec<_> = view.search.as_ref().unwrap().in_line(3).collect();
            assert_eq!(found, [(9..12, true)]);

            // Also in what is shown next.
            view.show(Ok("web web".into()), cx);
            view.previous_match(cx);
            let found: Vec<_> = view.search.as_ref().unwrap().in_line(0).collect();
            assert_eq!(found, [(0..3, false), (4..7, true)]);
            view.clear(cx);
            view.next_match(cx);

            assert!(view.close_search(window, cx));
            assert!(!view.close_search(window, cx));
        });
    }
}
