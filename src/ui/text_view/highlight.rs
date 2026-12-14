//! Colors for describe output, YAML and logs.

use crate::ui::theme;

/// Splits a `key: value` line after the colon.
pub fn split_key(line: &str) -> Option<(&str, &str)> {
    let colon = line
        .match_indices(':')
        .map(|(ix, _)| ix)
        .find(|ix| matches!(line.as_bytes().get(ix + 1), None | Some(b' ')))?;
    let key = line[..colon].trim_start_matches([' ', '-']);
    let is_key = !key.is_empty()
        && key
            .chars()
            .all(|ch| ch.is_alphanumeric() || " -_./()".contains(ch));
    is_key.then(|| line.split_at(colon + 1))
}

/// The length of the dash in front of an item of a YAML list, with the space around it.
pub fn list_marker(line: &str) -> usize {
    let text = line.trim_start();
    let indent = line.len() - text.len();
    if text.starts_with("- ") {
        indent + 2
    } else {
        0
    }
}

/// Colors the value of a `key: value` line by what it looks like.
pub fn value_color(value: &str) -> u32 {
    let value = value.trim();
    let is_quoted = value.starts_with(['"', '\'']);
    let value = value.trim_matches(['"', '\'']);
    match value {
        "" | "<none>" | "<unset>" | "<nil>" | "null" | "{}" | "[]" => theme::colors().muted,
        "True" | "true" | "Running" | "Ready" | "Active" | "Bound" | "Healthy" | "Succeeded" => {
            theme::colors().green
        }
        "False" | "false" | "Pending" | "Waiting" | "Terminated" => theme::colors().yellow,
        "Failed" | "Error" | "CrashLoopBackOff" | "OOMKilled" | "ImagePullBackOff" => {
            theme::colors().red
        }
        _ if value.starts_with(|ch: char| ch.is_ascii_digit()) && !value.contains(' ') => {
            theme::colors().orange
        }
        _ if is_quoted => theme::colors().green,
        _ => theme::colors().text,
    }
}

/// The length of a timestamp at the start of a log line, such as `2026-12-11T10:06:14.123Z`,
/// with the spaces after it; zero if there is none.
pub fn timestamp_len(line: &str) -> usize {
    let bytes = line.as_bytes();
    let is = |at: usize, any: &[u8]| bytes.get(at).is_some_and(|byte| any.contains(byte));
    let digits = |at: usize, count: usize| {
        bytes
            .get(at..at + count)
            .is_some_and(|digits| digits.iter().all(u8::is_ascii_digit))
    };
    let bracketed = is(0, b"[");
    let start = usize::from(bracketed);
    let date_time = [(0, 4), (5, 2), (8, 2), (11, 2), (14, 2), (17, 2)]
        .iter()
        .all(|&(at, count)| digits(start + at, count))
        && [
            (4, b"-" as &[u8]),
            (7, b"-"),
            (10, b"T "),
            (13, b":"),
            (16, b":"),
        ]
        .iter()
        .all(|&(at, any)| is(start + at, any));
    if !date_time {
        return 0;
    }
    let mut end = start + 19;
    if is(end, b".,") {
        end += 1;
        while digits(end, 1) {
            end += 1;
        }
    }
    if is(end, b"Z") {
        end += 1;
    } else if is(end, b"+-") && digits(end + 1, 2) {
        end += 3;
        end += usize::from(is(end, b":"));
        end += if digits(end, 2) { 2 } else { 0 };
    }
    if bracketed {
        if !is(end, b"]") {
            return 0;
        }
        end += 1;
    }
    if end < bytes.len() && !is(end, b" ") {
        return 0;
    }
    while is(end, b" ") {
        end += 1;
    }
    end
}

/// The length of the header of a klog line, such as `I1211 10:06:14.123456       1 `, before
/// the file and line it came from; zero if there is none.
pub fn klog_header_len(line: &str) -> usize {
    let bytes = line.as_bytes();
    let is = |at: usize, any: &[u8]| bytes.get(at).is_some_and(|byte| any.contains(byte));
    let digits = |at: usize| {
        let count = bytes[at.min(bytes.len())..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        at + count
    };
    let header = is(0, b"IWEF")
        && digits(1) == 5
        && is(5, b" ")
        && [(6, 8), (9, 11), (12, 14)]
            .iter()
            .all(|&(start, end)| digits(start) == end)
        && is(8, b":")
        && is(11, b":");
    if !header {
        return 0;
    }
    let mut end = 14;
    if is(end, b".") {
        end = digits(end + 1);
    }
    let spaces = |at: usize| at + bytes[at..].iter().take_while(|&&byte| byte == b' ').count();
    let thread = spaces(end);
    let after = digits(thread);
    if thread == end || after == thread || !is(after, b" ") {
        return 0;
    }
    spaces(after)
}

/// Colors a log line by its level, if it has a recognizable one.
pub fn log_color(line: &str) -> u32 {
    // The level is near the start; looking further finds words in the message.
    let head: String = line.chars().take(80).collect::<String>().to_uppercase();
    let has = |levels: &[&str]| {
        head.split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|word| levels.contains(&word))
    };
    let klog = |level: char| {
        let mut chars = line.chars();
        chars.next() == Some(level) && chars.take(4).filter(char::is_ascii_digit).count() == 4
    };
    if klog('E') || klog('F') || has(&["ERROR", "ERR", "FATAL", "PANIC", "CRITICAL"]) {
        theme::colors().red
    } else if klog('W') || has(&["WARN", "WARNING"]) {
        theme::colors().yellow
    } else if has(&["DEBUG", "TRACE"]) {
        theme::colors().muted
    } else {
        theme::colors().text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_keys_from_values() {
        assert_eq!(split_key("Name:  web"), Some(("Name:", "  web")));
        assert_eq!(split_key("  - image: a:b"), Some(("  - image:", " a:b")));
        assert_eq!(split_key("spec:"), Some(("spec:", "")));
        assert_eq!(split_key("  http://host:80"), None);
        assert_eq!(split_key("  \"quoted\": 1"), None);
    }

    #[test]
    fn colors_values() {
        assert_eq!(value_color("  <none>"), theme::colors().muted);
        assert_eq!(value_color(" True"), theme::colors().green);
        assert_eq!(value_color(" 8080/TCP"), theme::colors().orange);
        assert_eq!(value_color(" nginx:1.27"), theme::colors().text);
        assert_eq!(value_color(" 'a b'"), theme::colors().green);
    }

    #[test]
    fn finds_timestamps() {
        assert_eq!(timestamp_len("2026-12-11T10:06:14.123456789Z hi"), 31);
        assert_eq!(timestamp_len("2026-12-11 10:06:14,123 INFO"), 24);
        assert_eq!(timestamp_len("[2026-12-11T10:06:14+08:00] x"), 28);
        assert_eq!(timestamp_len("2026-12-11T10:06:14Z"), 20);
        assert_eq!(timestamp_len("2026-12-11T10:06:14Zx"), 0);
        assert_eq!(timestamp_len("2026-12-11 hello"), 0);
        assert_eq!(timestamp_len("hello"), 0);
    }

    #[test]
    fn finds_klog_headers() {
        assert_eq!(
            klog_header_len("I1212 04:47:06.401850       1 a.go:1] x"),
            30
        );
        assert_eq!(klog_header_len("E1212 04:47:06 1 a.go:1] x"), 17);
        assert_eq!(klog_header_len("I1212 04:47:06.401850 oops"), 0);
        assert_eq!(klog_header_len("Info 1212"), 0);
        assert_eq!(klog_header_len("I1212"), 0);
    }

    #[test]
    fn colors_logs_by_level() {
        assert_eq!(
            log_color("E1211 10:06:14 controller.go:1] oops"),
            theme::colors().red
        );
        assert_eq!(
            log_color("2026-12-11 level=warn msg=x"),
            theme::colors().yellow
        );
        assert_eq!(log_color(r#"{"level":"error"}"#), theme::colors().red);
        assert_eq!(log_color("Everything is fine"), theme::colors().text);
        assert_eq!(
            log_color("[INFO] plugin/errors: terror"),
            theme::colors().text
        );
    }
}
