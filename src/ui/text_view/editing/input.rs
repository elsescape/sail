//! Connects the editor to the platform's input methods, which count in UTF-16.
//!
//! They only get to see the line of the cursor.

use std::ops::Range;

use gpui::{
    Bounds, Context, EntityInputHandler, Pixels, Point, SharedString, UTF16Selection, Window,
};

use super::{Kind, Position, Selection, TextView};

impl TextView {
    fn cursor_line(&self) -> SharedString {
        self.lines
            .get(self.cursor().line)
            .cloned()
            .unwrap_or_default()
    }

    /// Replaces the given range, the composition or the selection, and returns where it started.
    fn type_text(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> usize {
        let line = self.cursor().line;
        let composing = self
            .editing
            .as_mut()
            .and_then(|editing| editing.composing.take());
        let range = range_utf16
            .map(|range| from_utf16(&self.cursor_line(), &range))
            .or(composing);
        if let Some(range) = range {
            let at = |offset| Position { line, offset };
            self.selection = Some(Selection::at(at(range.start)));
            if !range.is_empty() || !text.is_empty() {
                self.replace(at(range.start)..at(range.end), text, Some(Kind::Typing), cx);
            }
        } else {
            let kind = (!text.contains('\n')).then_some(Kind::Typing);
            self.replace_selection(text, kind, cx);
        }
        self.cursor().offset.saturating_sub(text.len())
    }
}

impl EntityInputHandler for TextView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let line = self.cursor_line();
        let range = from_utf16(&line, &range);
        actual_range.replace(to_utf16(&line, &range));
        Some(line[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let line = self.cursor_line();
        let cursor = self.cursor();
        let range = match self.selection {
            Some(selection) if selection.start().line == selection.end().line => {
                selection.start().offset..selection.end().offset
            }
            _ => cursor.offset..cursor.offset,
        };
        Some(UTF16Selection {
            range: to_utf16(&line, &range),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let composing = self.editing.as_ref()?.composing.as_ref()?;
        Some(to_utf16(&self.cursor_line(), composing))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(editing) = &mut self.editing {
            editing.composing = None;
        }
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.can_edit() {
            self.type_text(range, text, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit() {
            return;
        }
        // What is being composed is always within a line.
        let text = &text.replace(['\n', '\r'], " ");
        let start = self.type_text(range, text, cx);
        if let Some(editing) = &mut self.editing {
            editing.composing = (!text.is_empty()).then(|| start..start + text.len());
        }
        if let Some(selected) = selected {
            let line = self.cursor().line;
            let offset = start + from_utf16(text, &selected).end;
            self.selection = Some(Selection::at(Position { line, offset }));
        }
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.editing.as_ref()?.cursor_bounds.get()
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

fn to_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    let count = |offset| text[..offset].encode_utf16().count();
    count(range.start)..count(range.end)
}

fn from_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    let find = |offset| {
        let mut utf16 = 0;
        for (ix, ch) in text.char_indices() {
            if utf16 >= offset {
                return ix;
            }
            utf16 += ch.len_utf16();
        }
        text.len()
    };
    find(range.start)..find(range.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_ranges() {
        assert_eq!(to_utf16("a中😀b", &(1..8)), 1..4);
        assert_eq!(from_utf16("a中😀b", &(1..4)), 1..8);
        assert_eq!(from_utf16("a", &(0..9)), 0..1);
    }
}
