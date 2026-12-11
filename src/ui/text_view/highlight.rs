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
        "" | "<none>" | "<unset>" | "<nil>" | "null" | "{}" | "[]" => theme::MUTED,
        "True" | "true" | "Running" | "Ready" | "Active" | "Bound" | "Healthy" | "Succeeded" => {
            theme::GREEN
        }
        "False" | "false" | "Pending" | "Waiting" | "Terminated" => theme::YELLOW,
        "Failed" | "Error" | "CrashLoopBackOff" | "OOMKilled" | "ImagePullBackOff" => theme::RED,
        _ if value.starts_with(|ch: char| ch.is_ascii_digit()) && !value.contains(' ') => {
            theme::ORANGE
        }
        _ if is_quoted => theme::GREEN,
        _ => theme::TEXT,
    }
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
        theme::RED
    } else if klog('W') || has(&["WARN", "WARNING"]) {
        theme::YELLOW
    } else if has(&["DEBUG", "TRACE"]) {
        theme::MUTED
    } else {
        theme::TEXT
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
        assert_eq!(value_color("  <none>"), theme::MUTED);
        assert_eq!(value_color(" True"), theme::GREEN);
        assert_eq!(value_color(" 8080/TCP"), theme::ORANGE);
        assert_eq!(value_color(" nginx:1.27"), theme::TEXT);
        assert_eq!(value_color(" 'a b'"), theme::GREEN);
    }

    #[test]
    fn colors_logs_by_level() {
        assert_eq!(
            log_color("E1211 10:06:14 controller.go:1] oops"),
            theme::RED
        );
        assert_eq!(log_color("2026-12-11 level=warn msg=x"), theme::YELLOW);
        assert_eq!(log_color(r#"{"level":"error"}"#), theme::RED);
        assert_eq!(log_color("Everything is fine"), theme::TEXT);
        assert_eq!(log_color("[INFO] plugin/errors: terror"), theme::TEXT);
    }
}
