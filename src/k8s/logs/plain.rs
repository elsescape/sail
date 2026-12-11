//! Making text of what programs write for terminals.

use std::{borrow::Cow, iter::Peekable, str::Chars};

const ESCAPE: char = '\u{1b}';
const BELL: char = '\u{7}';

/// Takes out colors and other instructions for terminals, and starts a new line where one would
/// be overwritten.
pub(super) fn plain(line: &str) -> Cow<'_, str> {
    if !line.chars().any(is_special) {
        return line.into();
    }
    let mut text = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            ESCAPE => skip_instruction(&mut chars),
            '\r' => {
                let ends_line = chars.peek().is_none_or(|&next| matches!(next, '\r' | '\n'));
                if !ends_line && !text.is_empty() {
                    text.push('\n');
                }
            }
            _ if is_special(ch) => {}
            _ => text.push(ch),
        }
    }
    text.into()
}

fn is_special(ch: char) -> bool {
    ch.is_control() && !matches!(ch, '\n' | '\t')
}

/// Goes past what follows the escape character.
fn skip_instruction(chars: &mut Peekable<Chars>) {
    // Whatever is wrong, the line goes on to its end.
    let more = |chars: &mut Peekable<Chars>| chars.next_if(|&ch| ch != '\n' && ch != ESCAPE);
    match more(chars) {
        Some('[') => while more(chars).is_some_and(|ch| !matches!(ch, '@'..='~')) {},
        // A title or a link, which ends with a bell or `ESC \`.
        Some(']' | 'P' | '_' | '^') => {
            while more(chars).is_some_and(|ch| ch != BELL) {}
            if chars.next_if_eq(&ESCAPE).is_some() {
                chars.next_if_eq(&'\\');
            }
        }
        // Such as the choice of a character set.
        Some(' '..='/') => while more(chars).is_some_and(|ch| matches!(ch, ' '..='/')) {},
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_out_instructions_for_terminals() {
        for (line, text) in [
            ("plain\ttext 中文\n", "plain\ttext 中文\n"),
            ("\x1b[31mred\x1b[0m \x1b[1;38;5;9mx\x1b[m\n", "red x\n"),
            ("\x1b]0;title\x07a\x1b]8;;http://x\x1b\\link\n", "alink\n"),
            ("\x1b(Ba\x1b7b\x1b\n", "ab\n"),
            ("cut off \x1b[31", "cut off "),
            ("cut off \x1b[3\nnext\x1b[", "cut off \nnext"),
            ("bell\x07 null\0\n", "bell null\n"),
            ("windows\r\n", "windows\n"),
            ("1%\r2%\r\r\n", "1%\n2%\n"),
            ("\r1%", "1%"),
            ("", ""),
        ] {
            assert_eq!(plain(line), text, "{line:?}");
        }
    }
}
