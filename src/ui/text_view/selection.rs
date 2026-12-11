//! Selecting text across lines.

use std::ops::Range;

use gpui::SharedString;

/// A place in the text: a line, and a byte offset in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub offset: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    anchor: Position,
    head: Position,
}

impl Selection {
    pub fn at(position: Position) -> Self {
        Self {
            anchor: position,
            head: position,
        }
    }

    pub fn all(lines: &[SharedString]) -> Self {
        Self {
            anchor: Position { line: 0, offset: 0 },
            head: Position {
                line: lines.len().saturating_sub(1),
                offset: lines.last().map_or(0, |line| line.len()),
            },
        }
    }

    pub fn word(lines: &[SharedString], position: Position) -> Self {
        // Names, images and addresses count as one word.
        let in_word = |ch: &char| ch.is_alphanumeric() || "-_./:@%".contains(*ch);
        let (before, after) = lines[position.line].split_at(position.offset);
        let length = |chars: &mut dyn Iterator<Item = char>| -> usize {
            chars.take_while(in_word).map(char::len_utf8).sum()
        };
        let start = position.offset - length(&mut before.chars().rev());
        let end = position.offset + length(&mut after.chars());
        Self::on_line(position.line, start..end)
    }

    pub fn line(lines: &[SharedString], line: usize) -> Self {
        Self::on_line(line, 0..lines[line].len())
    }

    fn on_line(line: usize, range: Range<usize>) -> Self {
        Self {
            anchor: Position {
                line,
                offset: range.start,
            },
            head: Position {
                line,
                offset: range.end,
            },
        }
    }

    pub fn extend_to(&mut self, position: Position) {
        self.head = position;
    }

    /// The end that moves.
    pub fn head(&self) -> Position {
        self.head
    }

    pub fn start(&self) -> Position {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> Position {
        self.anchor.max(self.head)
    }

    /// The selection with both of its ends changed.
    pub fn map(self, change: impl Fn(Position) -> Position) -> Self {
        Self {
            anchor: change(self.anchor),
            head: change(self.head),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The selected bytes of a line that is `len` bytes long.
    pub fn range_in_line(&self, line: usize, len: usize) -> Range<usize> {
        let (start, end) = (self.start(), self.end());
        if line < start.line || line > end.line {
            return 0..0;
        }
        let from = if line == start.line { start.offset } else { 0 };
        let to = if line == end.line { end.offset } else { len };
        from.min(len)..to.min(len)
    }

    pub fn text(&self, lines: &[SharedString]) -> String {
        let first = self.anchor.line.min(self.head.line);
        let last = self.anchor.line.max(self.head.line);
        (first..=last)
            .filter_map(|ix| {
                let line = lines.get(ix)?;
                Some(&line[self.range_in_line(ix, line.len())])
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> Vec<SharedString> {
        ["Name:  web-1", "", "Image: a/b:c, é"]
            .map(SharedString::from)
            .to_vec()
    }

    fn at(line: usize, offset: usize) -> Position {
        Position { line, offset }
    }

    #[test]
    fn selects_across_lines_in_either_direction() {
        let mut selection = Selection::at(at(2, 5));
        assert!(selection.is_empty());
        selection.extend_to(at(0, 7));
        assert_eq!(selection.text(&lines()), "web-1\n\nImage");
        assert_eq!(selection.range_in_line(1, 0), 0..0);
        assert_eq!(selection.range_in_line(3, 9), 0..0);
    }

    #[test]
    fn selects_words_lines_and_everything() {
        let lines = lines();
        assert_eq!(Selection::word(&lines, at(0, 9)).text(&lines), "web-1");
        assert_eq!(Selection::word(&lines, at(2, 8)).text(&lines), "a/b:c");
        assert_eq!(Selection::line(&lines, 2).text(&lines), "Image: a/b:c, é");
        assert_eq!(Selection::all(&lines).text(&lines), lines.join("\n"));
    }
}
