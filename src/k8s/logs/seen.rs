//! What was read before, to go on from there without repeating any of it.

use std::{
    collections::{HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
};

use k8s_openapi::jiff::Timestamp;

/// How far to go back, in seconds, as a container may have written something before it was
/// known to have restarted.
const OVERLAP: i64 = 30;
/// How many lines to know again, however many there are in that time.
const MAX_RECENT: usize = 100_000;

#[derive(Default)]
pub(super) struct Seen {
    /// The time of the last line.
    last: Option<Timestamp>,
    /// Lines up to this may be repeated.
    resumed_at: Option<Timestamp>,
    recent: VecDeque<(Timestamp, u64)>,
    hashes: HashSet<u64>,
}

impl Seen {
    /// Notes a line that starts with its time, and returns whether it is new.
    pub(super) fn accept(&mut self, line: &str) -> bool {
        let Some((time, _)) = split_time(split_prefix(line).1) else {
            return true;
        };
        let mut hasher = DefaultHasher::new();
        line.hash(&mut hasher);
        let hash = hasher.finish();
        let may_repeat = self.resumed_at.is_some_and(|resumed| time <= resumed);
        if may_repeat && self.hashes.contains(&hash) {
            return false;
        }
        if self.hashes.insert(hash) {
            self.recent.push_back((time, hash));
        }
        let last = self.last.map_or(time, |last| last.max(time));
        self.last = Some(last);
        while let Some(&(time, hash)) = self.recent.front()
            && (time.as_second() < last.as_second() - 2 * OVERLAP || self.recent.len() > MAX_RECENT)
        {
            self.recent.pop_front();
            self.hashes.remove(&hash);
        }
        true
    }

    /// Prepares for going on, and returns since when; `None` if there was nothing yet.
    pub(super) fn resume(&mut self) -> Option<Timestamp> {
        self.resumed_at = self.last;
        Timestamp::from_second(self.last?.as_second() - OVERLAP).ok()
    }
}

/// Takes off the `[pod/name/container] ` that `kubectl` puts before the lines of many pods.
pub(super) fn split_prefix(line: &str) -> (&str, &str) {
    let end = line.starts_with("[pod/").then(|| line.find("] ")).flatten();
    match end {
        Some(end) => line.split_at(end + 2),
        None => ("", line),
    }
}

/// Takes off the time that a line starts with.
pub(super) fn split_time(line: &str) -> Option<(Timestamp, &str)> {
    let (time, text) = line.split_once(' ')?;
    Some((time.parse().ok()?, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_nothing_after_going_on() {
        let line = |second: u32, text: &str| format!("2026-01-01T00:01:{second:02}.5Z {text}\n");
        let mut seen = Seen::default();
        assert_eq!(seen.resume(), None);
        assert!(seen.accept(&line(1, "a")));
        // Programs do repeat themselves.
        assert!(seen.accept(&line(1, "a")));
        assert!(seen.accept(&line(40, "b")));
        assert_eq!(seen.resume().unwrap().to_string(), "2026-01-01T00:01:10Z");
        assert!(!seen.accept(&line(40, "b")));
        // Another container wrote this before the last line was read.
        assert!(seen.accept(&line(39, "c")));
        assert!(seen.accept(&line(41, "d")));
        assert!(seen.accept(&line(41, "d")));
        assert!(seen.accept("not from a program"));
        // Those of several pods say which one wrote them.
        assert!(seen.accept(&format!("[pod/web-1/app] {}", line(41, "e"))));
        seen.resume();
        assert!(!seen.accept(&format!("[pod/web-1/app] {}", line(41, "e"))));
        assert!(seen.accept(&format!("[pod/web-2/app] {}", line(41, "e"))));
    }

    #[test]
    fn takes_off_the_pod() {
        assert_eq!(split_prefix("[pod/a/b] x\n"), ("[pod/a/b] ", "x\n"));
        assert_eq!(split_prefix("[INFO] x"), ("", "[INFO] x"));
    }

    #[test]
    fn takes_off_the_time() {
        let (time, text) = split_time("2026-01-01T00:00:00.123456789Z  a b\n").unwrap();
        assert_eq!(time.as_second(), 1_767_225_600);
        assert_eq!(text, " a b\n");
        assert!(split_time("a b").is_none());
    }
}
