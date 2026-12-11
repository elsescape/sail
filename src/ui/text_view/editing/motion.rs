//! Where the cursor goes.

use gpui::SharedString;

use crate::ui::text_view::selection::Position;

const PAGE: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Start,
    End,
}

impl Motion {
    /// Whether the cursor should stay in its column, past lines that are shorter.
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Up | Self::Down | Self::PageUp | Self::PageDown)
    }

    /// Where this leads to from `from`. `column` counts characters.
    pub fn apply(self, lines: &[SharedString], from: Position, column: usize) -> Position {
        let last = lines.len() - 1;
        let Position { line, offset } = from;
        let text = &lines[line];
        let in_column = |line: usize| Position {
            line,
            offset: lines[line]
                .char_indices()
                .nth(column)
                .map_or(lines[line].len(), |(offset, _)| offset),
        };
        let end_of = |line: usize| Position {
            line,
            offset: lines[line].len(),
        };
        let start_of = |line: usize| Position { line, offset: 0 };
        match self {
            Self::Left | Self::WordLeft if offset == 0 => match line.checked_sub(1) {
                Some(line) => end_of(line),
                None => from,
            },
            Self::Right | Self::WordRight if offset == text.len() => {
                if line == last {
                    from
                } else {
                    start_of(line + 1)
                }
            }
            Self::Left => {
                let length = text[..offset].chars().next_back().map_or(0, char::len_utf8);
                Position {
                    line,
                    offset: offset - length,
                }
            }
            Self::Right => {
                let length = text[offset..].chars().next().map_or(0, char::len_utf8);
                Position {
                    line,
                    offset: offset + length,
                }
            }
            Self::WordLeft => Position {
                line,
                offset: offset - word_length(text[..offset].chars().rev()),
            },
            Self::WordRight => Position {
                line,
                offset: offset + word_length(text[offset..].chars()),
            },
            Self::Up if line == 0 => start_of(0),
            Self::Down if line == last => end_of(last),
            Self::Up => in_column(line - 1),
            Self::Down => in_column(line + 1),
            Self::PageUp => in_column(line.saturating_sub(PAGE)),
            Self::PageDown => in_column((line + PAGE).min(last)),
            Self::LineStart => {
                // To the text, or to before its indentation from there.
                let indent = indent(text);
                Position {
                    line,
                    offset: if offset == indent { 0 } else { indent },
                }
            }
            Self::LineEnd => end_of(line),
            Self::Start => start_of(0),
            Self::End => end_of(last),
        }
    }
}

/// How many spaces a line starts with.
pub fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// The bytes up to the end of the next word.
fn word_length(chars: impl Iterator<Item = char>) -> usize {
    let is_word = |ch: &char| ch.is_alphanumeric() || *ch == '_';
    let mut chars = chars.peekable();
    let mut length = 0;
    while let Some(ch) = chars.next_if(|ch| !is_word(ch)) {
        length += ch.len_utf8();
    }
    while let Some(ch) = chars.next_if(is_word) {
        length += ch.len_utf8();
    }
    length
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_through_text() {
        let lines = ["  key: 中文", "", "long-name"].map(SharedString::from);
        let go = |motion: Motion, line, offset| {
            let to = motion.apply(&lines, Position { line, offset }, 7);
            (to.line, to.offset)
        };
        assert_eq!(go(Motion::Right, 0, 7), (0, 10));
        assert_eq!(go(Motion::Left, 0, 10), (0, 7));
        assert_eq!(go(Motion::Left, 1, 0), (0, 13));
        assert_eq!(go(Motion::Right, 1, 0), (2, 0));
        assert_eq!(go(Motion::Right, 2, 9), (2, 9));
        assert_eq!(go(Motion::Left, 0, 0), (0, 0));
        assert_eq!(go(Motion::WordRight, 2, 0), (2, 4));
        assert_eq!(go(Motion::WordLeft, 2, 9), (2, 5));
        // Columns are characters, and lines may be shorter.
        assert_eq!(go(Motion::Down, 0, 7), (1, 0));
        assert_eq!(go(Motion::Down, 1, 0), (2, 7));
        assert_eq!(go(Motion::PageUp, 2, 7), (0, 7));
        assert_eq!(go(Motion::Up, 0, 7), (0, 0));
        assert_eq!(go(Motion::LineStart, 0, 9), (0, 2));
        assert_eq!(go(Motion::LineStart, 0, 2), (0, 0));
        assert_eq!(go(Motion::End, 0, 2), (2, 9));
    }
}
