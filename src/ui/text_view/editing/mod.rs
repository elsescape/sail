//! Changing the text.

mod input;
mod keys;
mod motion;

use std::{cell::Cell, mem, ops::Range, rc::Rc};

use gpui::{
    Bounds, ClipboardItem, Context, FocusHandle, Pixels, ScrollStrategy, SharedString, Window,
};

pub use self::keys::{EditText, KEY_CONTEXT, MoveCursor, bind_keys};
use self::motion::{Motion, indent};
use super::{
    Content, Syntax, TextView,
    selection::{Position, Selection},
};

const TAB: usize = 2;
/// How many changes can be undone, each of which takes up some memory.
const MAX_UNDO: usize = 500;

/// What is needed for text that can be changed.
pub(super) struct Editing {
    pub(super) focus_handle: FocusHandle,
    /// The text before any changes.
    original: Vec<SharedString>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The latest change, if what comes next may be undone together with it.
    latest: Option<Kind>,
    /// The column to keep when moving up or down.
    column: Option<usize>,
    /// What an input method is still composing, in the line of the cursor.
    composing: Option<Range<usize>>,
    /// Whether the text cannot be changed for now.
    locked: bool,
    /// Where the cursor was drawn, for input methods to show up next to it.
    pub(super) cursor_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

struct Snapshot {
    lines: Vec<SharedString>,
    selection: Option<Selection>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Typing,
    Deleting,
}

impl TextView {
    /// Text to be changed, which is yet to come.
    pub fn editor(cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(Syntax::Fields);
        view.content = Content::Loading;
        view.editing = Some(Editing {
            focus_handle: cx.focus_handle(),
            original: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            latest: None,
            column: None,
            composing: None,
            locked: false,
            cursor_bounds: Rc::default(),
        });
        view
    }

    /// Lets the user change `text`.
    pub fn edit(&mut self, text: &str, cx: &mut Context<Self>) {
        self.set_content(Content::Text(String::new()), cx);
        self.lines = split_lines(text);
        if let Some(editing) = &mut self.editing {
            editing.original = self.lines.clone();
        }
        self.selection = Some(Selection::at(Position { line: 0, offset: 0 }));
        self.update_rows(cx);
        self.find_matches(cx);
    }

    /// What has the keyboard while the text is changed.
    pub fn editor_focus(&self) -> Option<&FocusHandle> {
        Some(&self.editing.as_ref()?.focus_handle)
    }

    pub fn is_changed(&self) -> bool {
        self.editing
            .as_ref()
            .is_some_and(|editing| editing.original != self.lines)
    }

    /// The text with the changes so far.
    pub fn edited_text(&self) -> String {
        self.lines.join("\n")
    }

    pub(super) fn cursor(&self) -> Position {
        self.selection
            .map_or(Position { line: 0, offset: 0 }, |selection| {
                selection.head()
            })
    }

    /// Sets whether the text cannot be changed for now.
    pub fn set_locked(&mut self, locked: bool) {
        if let Some(editing) = &mut self.editing {
            editing.locked = locked;
        }
    }

    /// Whether there is text to change already.
    fn can_edit(&self) -> bool {
        let editing = self.editing.as_ref();
        editing.is_some_and(|editing| !editing.locked) && !self.lines.is_empty()
    }

    pub(super) fn move_cursor(
        &mut self,
        action: &MoveCursor,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit() {
            return;
        }
        let MoveCursor { motion, select } = *action;
        let selection = self.selection.unwrap_or(Selection::at(self.cursor()));
        let (to, column) = match motion {
            Motion::Left if !select && !selection.is_empty() => (selection.start(), None),
            Motion::Right if !select && !selection.is_empty() => (selection.end(), None),
            _ => {
                let cursor = selection.head();
                let column = self
                    .editing
                    .as_ref()
                    .and_then(|editing| editing.column)
                    .unwrap_or_else(|| self.lines[cursor.line][..cursor.offset].chars().count());
                let to = motion.apply(&self.lines, cursor, column);
                (to, motion.is_vertical().then_some(column))
            }
        };
        self.place_cursor(to, select, cx);
        if let Some(editing) = &mut self.editing {
            editing.column = column;
        }
    }

    fn place_cursor(&mut self, to: Position, select: bool, cx: &mut Context<Self>) {
        match &mut self.selection {
            Some(selection) if select => selection.extend_to(to),
            selection => *selection = Some(Selection::at(to)),
        }
        self.settle();
        self.show_cursor(cx);
    }

    /// Makes what comes next a change of its own.
    pub(super) fn settle(&mut self) {
        if let Some(editing) = &mut self.editing {
            editing.latest = None;
            editing.column = None;
            editing.composing = None;
        }
    }

    fn show_cursor(&mut self, cx: &mut Context<Self>) {
        let Position { line, offset } = self.cursor();
        self.scroll.scroll_to_item(line, ScrollStrategy::Nearest);
        self.scroll_sideways_to(line, offset..offset, cx);
        cx.notify();
    }

    pub(super) fn edit_text(&mut self, action: &EditText, _: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        match *action {
            EditText::Newline => {
                let text = format!("\n{}", " ".repeat(self.next_indent()));
                self.replace_selection(&text, None, cx);
            }
            EditText::Delete(motion) => self.delete(motion, cx),
            EditText::Indent => self.indent(cx),
            EditText::Outdent => self.outdent(cx),
            EditText::Copy => self.copy_selection(cx),
            EditText::Cut => {
                self.copy_selection(cx);
                self.replace_selection("", None, cx);
            }
            EditText::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace_selection(&text, None, cx);
                }
            }
            EditText::SelectAll => {
                self.settle();
                self.select_all(cx);
            }
            EditText::Undo => self.travel(|editing| (&mut editing.undo, &mut editing.redo), cx),
            EditText::Redo => self.travel(|editing| (&mut editing.redo, &mut editing.undo), cx),
        }
    }

    fn copy_selection(&self, cx: &mut Context<Self>) {
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// Goes one change back or forth.
    fn travel(
        &mut self,
        stacks: impl FnOnce(&mut Editing) -> (&mut Vec<Snapshot>, &mut Vec<Snapshot>),
        cx: &mut Context<Self>,
    ) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let (from, to) = stacks(editing);
        if let Some(snapshot) = from.pop() {
            to.push(Snapshot {
                lines: mem::replace(&mut self.lines, snapshot.lines),
                selection: mem::replace(&mut self.selection, snapshot.selection),
            });
            self.settle();
            self.after_change(cx);
        }
    }

    /// Remembers how things are, unless this goes on with the latest change.
    fn remember(&mut self, kind: Option<Kind>) {
        if let Some(editing) = &mut self.editing {
            if kind.is_none() || kind != editing.latest {
                editing.undo.push(Snapshot {
                    lines: self.lines.clone(),
                    selection: self.selection,
                });
                if editing.undo.len() > MAX_UNDO {
                    editing.undo.remove(0);
                }
                editing.redo.clear();
            }
            editing.latest = kind;
            editing.column = None;
        }
    }

    fn after_change(&mut self, cx: &mut Context<Self>) {
        self.update_rows(cx);
        self.find_matches(cx);
        self.show_cursor(cx);
    }

    fn replace_selection(&mut self, text: &str, kind: Option<Kind>, cx: &mut Context<Self>) {
        let cursor = self.cursor();
        let range = self.selection.map_or(cursor..cursor, |selection| {
            selection.start()..selection.end()
        });
        if !range.is_empty() || !text.is_empty() {
            self.replace(range, text, kind, cx);
        }
    }

    /// Replaces a part of the text, and moves the cursor to the end of it.
    fn replace(
        &mut self,
        range: Range<Position>,
        text: &str,
        kind: Option<Kind>,
        cx: &mut Context<Self>,
    ) {
        self.remember(kind);
        let Range { start, end } = range;
        let before = &self.lines[start.line][..start.offset];
        let after = &self.lines[end.line][end.offset..];
        let mut lines = split_lines(&format!("{before}{text}"));
        let cursor = Position {
            line: start.line + lines.len() - 1,
            offset: lines.last().map_or(0, |line| line.len()),
        };
        if let Some(last) = lines.last_mut() {
            *last = format!("{last}{after}").into();
        }
        self.lines.splice(start.line..=end.line, lines);
        self.selection = Some(Selection::at(cursor));
        self.after_change(cx);
    }

    fn delete(&mut self, motion: Motion, cx: &mut Context<Self>) {
        let selection = self.selection.unwrap_or(Selection::at(self.cursor()));
        let cursor = selection.head();
        let range = if !selection.is_empty() {
            selection.start()..selection.end()
        } else if motion == Motion::Left
            && cursor.offset > TAB
            && cursor.offset <= indent(&self.lines[cursor.line])
        {
            // A whole step of the indentation.
            let offset = (cursor.offset - 1) / TAB * TAB;
            Position { offset, ..cursor }..cursor
        } else {
            let to = match motion.apply(&self.lines, cursor, 0) {
                // At the end of a line, this joins it with the next one.
                to if to == cursor && motion == Motion::LineEnd => {
                    Motion::Right.apply(&self.lines, cursor, 0)
                }
                to => to,
            };
            // The start of a line may be behind the cursor, if that is in the indentation.
            cursor.min(to)..cursor.max(to)
        };
        if !range.is_empty() {
            self.replace(range, "", Some(Kind::Deleting), cx);
        }
    }

    /// How far to indent a line that is started at the cursor.
    fn next_indent(&self) -> usize {
        let Position { line, offset } = self.cursor();
        let before = &self.lines[line][..offset];
        let text = before.trim();
        let in_list = if text.starts_with("- ") { TAB } else { 0 };
        let in_key = if text.ends_with(':') { TAB } else { 0 };
        indent(before) + in_list + in_key
    }

    fn selected_lines(&self) -> Range<usize> {
        let cursor = self.cursor();
        let (start, end) = self.selection.map_or((cursor, cursor), |selection| {
            (selection.start(), selection.end())
        });
        // Not a line of which nothing is selected.
        let end = if end.offset == 0 && end.line > start.line {
            end.line
        } else {
            end.line + 1
        };
        start.line..end
    }

    fn indent(&mut self, cx: &mut Context<Self>) {
        let lines = self.selected_lines();
        if lines.len() == 1 {
            let step = TAB - self.cursor().offset % TAB;
            self.replace_selection(&" ".repeat(step), None, cx);
            return;
        }
        self.change_lines(
            lines,
            |line| {
                if line.is_empty() {
                    line.clone()
                } else {
                    format!("{}{line}", " ".repeat(TAB)).into()
                }
            },
            cx,
        );
    }

    fn outdent(&mut self, cx: &mut Context<Self>) {
        let lines = self.selected_lines();
        self.change_lines(
            lines,
            |line| SharedString::from(line[indent(line).min(TAB)..].to_string()),
            cx,
        );
    }

    /// Changes the start of some lines, with the selection staying on the same text.
    fn change_lines(
        &mut self,
        range: Range<usize>,
        change: impl Fn(&SharedString) -> SharedString,
        cx: &mut Context<Self>,
    ) {
        self.remember(None);
        let before: Vec<_> = range.clone().map(|ix| self.lines[ix].len()).collect();
        for line in &mut self.lines[range.clone()] {
            *line = change(line);
        }
        let lines = &self.lines;
        let moved = |position: Position| {
            let Some(ix) = position.line.checked_sub(range.start) else {
                return position;
            };
            let (Some(before), true) = (before.get(ix), position.offset > 0) else {
                return position;
            };
            let after = lines[position.line].len();
            Position {
                offset: (position.offset + after).saturating_sub(*before),
                ..position
            }
        };
        self.selection = self.selection.map(|selection| selection.map(moved));
        self.after_change(cx);
    }
}

/// The lines of a text, of which there is always one.
fn split_lines(text: &str) -> Vec<SharedString> {
    text.split('\n')
        .map(|line| SharedString::from(line.trim_end_matches('\r').to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings;
    use gpui::{Entity, TestAppContext, VisualTestContext};

    fn open<'a>(
        text: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<TextView>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            settings::init(cx);
            bind_keys(cx);
        });
        cx.add_window_view(|window, cx| {
            let mut view = TextView::editor(cx);
            view.edit(text, cx);
            window.focus(view.editor_focus().unwrap(), cx);
            view
        })
    }

    fn text(view: &Entity<TextView>, cx: &VisualTestContext) -> String {
        view.read_with(cx, |view, _| view.edited_text())
    }

    #[gpui::test]
    fn types_deletes_and_undoes(cx: &mut TestAppContext) {
        let (view, cx) = open("spec:\n  replicas: 1\n", cx);
        cx.simulate_keystrokes("down end backspace");
        cx.simulate_input("23");
        assert_eq!(text(&view, cx), "spec:\n  replicas: 23\n");
        assert!(view.read_with(cx, |view, _| view.is_changed()));
        cx.simulate_keystrokes("cmd-z");
        assert_eq!(text(&view, cx), "spec:\n  replicas: \n");
        cx.simulate_keystrokes("cmd-z");
        assert!(!view.read_with(cx, |view, _| view.is_changed()));
        cx.simulate_keystrokes("cmd-shift-z cmd-shift-z");
        assert_eq!(text(&view, cx), "spec:\n  replicas: 23\n");
        // Everything, and then nothing to delete.
        cx.simulate_keystrokes("cmd-a backspace backspace delete ctrl-k cmd-backspace");
        assert_eq!(text(&view, cx), "");
        cx.simulate_keystrokes("cmd-z");
        assert_eq!(text(&view, cx), "spec:\n  replicas: 23\n");
    }

    #[gpui::test]
    fn indents_new_lines(cx: &mut TestAppContext) {
        let (view, cx) = open("a:\n  - name: x", cx);
        cx.simulate_keystrokes("end enter");
        cx.simulate_input("b: 1");
        cx.simulate_keystrokes("cmd-down enter");
        cx.simulate_input("c:");
        cx.simulate_keystrokes("enter backspace backspace");
        cx.simulate_input("d");
        assert_eq!(text(&view, cx), "a:\n  b: 1\n  - name: x\n    c:\n  d");
    }

    #[gpui::test]
    fn indents_selected_lines(cx: &mut TestAppContext) {
        let (view, cx) = open("a\nb\nc", cx);
        cx.simulate_keystrokes("shift-down shift-down tab");
        assert_eq!(text(&view, cx), "  a\n  b\nc");
        cx.simulate_keystrokes("shift-tab shift-tab right");
        assert_eq!(text(&view, cx), "a\nb\nc");
        cx.simulate_input("x");
        assert_eq!(text(&view, cx), "a\nb\nxc");
    }

    #[gpui::test]
    fn composes_chinese(cx: &mut TestAppContext) {
        use gpui::EntityInputHandler as _;

        let (view, cx) = open("名: 旧\nb: 1", cx);
        cx.simulate_keystrokes("end");
        // As the input method sends it, with ranges in UTF-16.
        for (step, end) in [("n", 1), ("ni", 2), ("ni h", 4), ("ni hao", 6)] {
            view.update_in(cx, |view, window, cx| {
                view.replace_and_mark_text_in_range(None, step, Some(end..end), window, cx);
                let marked = view.marked_text_range(window, cx).unwrap();
                assert_eq!(marked, 4..4 + end);
            });
        }
        view.update_in(cx, |view, window, cx| {
            view.replace_text_in_range(None, "你好", window, cx);
            assert_eq!(view.marked_text_range(window, cx), None);
        });
        assert_eq!(text(&view, cx), "名: 旧你好\nb: 1");
        // Giving up leaves nothing behind.
        view.update_in(cx, |view, window, cx| {
            view.replace_and_mark_text_in_range(None, "shi", Some(3..3), window, cx);
            view.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        });
        assert_eq!(text(&view, cx), "名: 旧你好\nb: 1");
        cx.simulate_keystrokes("backspace left backspace");
        assert_eq!(text(&view, cx), "名: 你\nb: 1");
        // One step per stretch of typing, not per letter of pinyin.
        cx.simulate_keystrokes("cmd-z cmd-z cmd-z");
        assert_eq!(text(&view, cx), "名: 旧\nb: 1");
        // Dictation may send several lines.
        view.update_in(cx, |view, window, cx| {
            view.replace_and_mark_text_in_range(None, "x\ny", Some(3..3), window, cx);
            let marked = view.marked_text_range(window, cx).unwrap();
            assert_eq!(marked.len(), 3);
            view.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        });
        assert_eq!(text(&view, cx), "名: 旧\nb: 1");
    }

    #[gpui::test]
    fn cannot_be_changed_while_locked(cx: &mut TestAppContext) {
        let (view, cx) = open("a", cx);
        view.update(cx, |view, _| view.set_locked(true));
        cx.simulate_input("b");
        cx.simulate_keystrokes("delete enter");
        assert_eq!(text(&view, cx), "a");
        view.update(cx, |view, _| view.set_locked(false));
        cx.simulate_input("b");
        assert_eq!(text(&view, cx), "ba");
    }

    #[gpui::test]
    fn cuts_and_pastes_lines(cx: &mut TestAppContext) {
        let (view, cx) = open("one\ntwo\nthree", cx);
        cx.simulate_keystrokes("shift-down shift-right cmd-x");
        assert_eq!(text(&view, cx), "wo\nthree");
        cx.simulate_keystrokes("cmd-down cmd-v cmd-v");
        assert_eq!(text(&view, cx), "wo\nthreeone\ntone\nt");
        // Joins lines.
        cx.simulate_keystrokes("cmd-up cmd-right ctrl-k home ctrl-k");
        assert_eq!(text(&view, cx), "\ntone\nt");
    }
}
