//! Changing a table as a watch tells of changes.

use k8s_openapi::jiff::Timestamp;

use super::{Row, Table, parse::WatchEvent};
use crate::k8s::age::age;

/// Ages under this many seconds are shown to the second, and so are kept up to date here.
const YOUNG: i64 = 10 * 60;

impl Table {
    /// Takes in a change, and says whether there was one.
    pub(in crate::k8s) fn apply(&mut self, event: WatchEvent) -> bool {
        match event {
            WatchEvent::Changed(rows) => {
                for row in rows {
                    match self.rows.iter_mut().find(|old| is_same(old, &row)) {
                        Some(old) => *old = row,
                        None => self.rows.push(row),
                    }
                }
                true
            }
            WatchEvent::Deleted(rows) => {
                self.rows
                    .retain(|old| !rows.iter().any(|row| is_same(old, row)));
                true
            }
            WatchEvent::Bookmark | WatchEvent::Error(_) => false,
        }
    }

    /// Brings the ages that are shown to the second up to date, as the server wrote them when
    /// it was asked. Says whether there are any.
    pub(in crate::k8s) fn update_ages(&mut self, now: Timestamp) -> bool {
        let Some(ix) = self.column("AGE") else {
            return false;
        };
        let mut has_young = false;
        for row in &mut self.rows {
            let Some(created) = row.created else {
                continue;
            };
            let seconds = now.as_second() - created.as_second();
            if seconds < YOUNG
                && let Some(cell) = row.cells.get_mut(ix)
            {
                *cell = age(seconds);
                has_young = true;
            }
        }
        has_young
    }
}

fn is_same(a: &Row, b: &Row) -> bool {
    a.name == b.name && a.namespace == b.namespace
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::table::parse::{parse_watch_event, tests::PODS};

    fn event(kind: &str, (namespace, name): (&str, &str), restarts: u32) -> String {
        format!(
            r#"{{"type":"{kind}","object":{{"kind":"Table","metadata":{{"resourceVersion":"9"}},
            "rows":[{{"cells":["{name}",{restarts},"1s",null],
            "object":{{"metadata":{{"name":"{name}","namespace":"{namespace}","creationTimestamp":"2026-01-01T00:00:00Z"}}}}}}]}}}}"#
        )
    }

    fn names(table: &Table) -> Vec<&str> {
        table.rows.iter().map(|row| row.name.as_str()).collect()
    }

    #[test]
    fn follows_changes() {
        let mut table = Table::parse(PODS, true).unwrap();
        let apply =
            |table: &mut Table, line: &str| table.apply(parse_watch_event(line, true).unwrap());
        assert!(apply(&mut table, &event("ADDED", ("prod", "db"), 0)));
        assert!(apply(&mut table, &event("MODIFIED", ("prod", "web"), 11)));
        // The same name in another namespace is another object.
        assert!(apply(&mut table, &event("DELETED", ("prod", "api"), 0)));
        assert_eq!(names(&table), ["web", "api", "db"]);
        assert!(apply(&mut table, &event("DELETED", ("dev", "api"), 0)));
        assert!(!apply(
            &mut table,
            r#"{"type":"BOOKMARK","object":{"kind":"Table","metadata":{"resourceVersion":"10"}}}"#
        ));
        assert_eq!(names(&table), ["web", "db"]);
        assert_eq!(table.rows[0].cells, ["prod", "web", "11", "1s", ""]);
        assert!(table.rows[1].created.is_some());
    }

    #[test]
    fn says_when_the_watch_is_over() {
        let line = r#"{"type":"ERROR","object":{"kind":"Status","message":"too old resource version: 1 (439151)","code":410}}"#;
        assert_eq!(
            parse_watch_event(line, false).unwrap(),
            WatchEvent::Error("too old resource version: 1 (439151)".into())
        );
    }

    #[test]
    fn keeps_young_ages_up_to_date() {
        let mut table = Table::parse(PODS, false).unwrap();
        table.apply(parse_watch_event(&event("ADDED", ("prod", "db"), 0), false).unwrap());
        let at = |time: &str| time.parse::<Timestamp>().unwrap();
        assert!(table.update_ages(at("2026-01-01T00:05:30Z")));
        assert_eq!(table.rows[2].cells[2], "5m30s");
        // Older ones are left as the server wrote them.
        assert!(!table.update_ages(at("2026-01-02T00:00:00Z")));
        assert_eq!(table.rows[2].cells[2], "5m30s");
        assert_eq!(table.rows[0].cells[2], "5d3h");
    }

    #[test]
    fn reads_where_to_watch_from() {
        let listed = Table::parse_list(
            r#"{"kind":"Table","metadata":{"resourceVersion":"7"},"rows":[]}"#,
            false,
        )
        .unwrap();
        assert_eq!(listed.resource_version.as_deref(), Some("7"));
        // Plain lists cannot be watched as tables.
        let listed = Table::parse_list(
            r#"{"kind":"PodList","metadata":{"resourceVersion":"7"},"items":[]}"#,
            false,
        )
        .unwrap();
        assert_eq!(listed.resource_version, None);
    }
}
