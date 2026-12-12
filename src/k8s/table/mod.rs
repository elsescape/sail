pub(super) mod parse;
mod sort;
mod watch;

pub use sort::SortOrder;

use k8s_openapi::jiff::Timestamp;

use super::{
    quantity::{format_cpu, format_memory},
    usage::{Amount, UsageByName},
};

/// Rows printed by the API server, the same way `kubectl get` shows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub name: String,
    /// Only shown in wide output.
    pub wide: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub namespace: Option<String>,
    pub cells: Vec<String>,
    /// What owns it, as `Kind/name`.
    pub owners: Vec<String>,
    /// The group and kind of its object, in a table of several kinds.
    pub kind: Option<(String, String)>,
    /// When its object was made, if that is known.
    pub created: Option<Timestamp>,
}

impl Row {
    /// Whether every whitespace-separated term of `filter` occurs in some cell, and those after a
    /// `!` in none.
    pub fn matches(&self, filter: &str) -> bool {
        filter.split_whitespace().all(|term| {
            let (term, wanted) = match term.strip_prefix('!') {
                Some(term) => (term, false),
                None => (term, true),
            };
            let term = term.to_lowercase();
            let mut cells = self.cells.iter();
            // While just the `!` has been typed, everything matches.
            !wanted && term.is_empty()
                || cells.any(|cell| cell.to_lowercase().contains(&term)) == wanted
        })
    }
}

/// Columns with amounts of CPU and memory.
pub(super) const USAGE_COLUMNS: [&str; 2] = ["CPU", "MEM"];

impl Table {
    /// Adds columns for what is used.
    pub(super) fn add_usage(&mut self, usage: &UsageByName) {
        let at = self.column("AGE").unwrap_or(self.columns.len());
        // As k9s does, with the share of all there is when that is known, as it is for nodes.
        let has_share = usage.values().flatten().any(|amount| amount.of.is_some());
        let names: &[&str] = if has_share {
            &["CPU", "%CPU", "MEM", "%MEM"]
        } else {
            &USAGE_COLUMNS
        };
        let columns = names.iter().map(|name| Column {
            name: (*name).into(),
            wide: false,
        });
        self.columns.splice(at..at, columns);
        for row in &mut self.rows {
            let used = usage.get(&(row.namespace.clone(), row.name.clone()));
            let cells = match used {
                Some(&[cpu, memory]) if has_share => vec![
                    cell(cpu, format_cpu),
                    share(cpu),
                    cell(memory, format_memory),
                    share(memory),
                ],
                Some(&[cpu, memory]) => vec![cell(cpu, format_cpu), cell(memory, format_memory)],
                None => vec![String::new(); names.len()],
            };
            let at = at.min(row.cells.len());
            row.cells.splice(at..at, cells);
        }
    }

    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|column| column.name == name)
    }
}

/// What is used, as `1.5/4` when it is known how much there is.
fn cell(amount: Amount, format: fn(f64) -> String) -> String {
    let used = format(amount.used);
    match amount.of {
        Some(of) => format!("{used}/{}", format(of)),
        None => used,
    }
}

/// What is used as a share of all there is, as `12%`.
fn share(amount: Amount) -> String {
    match amount.of.filter(|of| *of > 0.) {
        Some(of) => {
            let percent = amount.used / of * 100.;
            if percent > 0. && percent < 0.5 {
                "<1%".into()
            } else {
                format!("{percent:.0}%")
            }
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::parse::tests::PODS;

    #[test]
    fn adds_usage() {
        let metrics = r#"{"items":[{"metadata":{"name":"web","namespace":"prod"},"containers":[
            {"name":"a","usage":{"cpu":"90m","memory":"1Gi"}},
            {"name":"b","usage":{"cpu":"20m","memory":"1Gi"}}]},
            {"metadata":{"name":"api","namespace":"dev"},"containers":[
            {"name":"a","usage":{"cpu":"2","memory":"900Mi"}}]}]}"#;
        let usage = crate::k8s::usage::parse_usage(metrics).unwrap();
        let mut table = Table::parse(PODS, true).unwrap();
        table.add_usage(&usage);
        assert_eq!(
            table.rows[0].cells,
            ["prod", "web", "10", "110m", "2Gi", "5d3h", "10.0.0.1"]
        );
        let order = |column: &str| SortOrder {
            column: column.into(),
            descending: true,
        };
        table.sort(Some(&order("CPU")));
        assert_eq!(table.rows[0].name, "api");
        table.sort(Some(&order("MEM")));
        assert_eq!(table.rows[0].name, "web");
    }

    #[test]
    fn adds_shares_when_all_there_is_is_known() {
        const GI: f64 = 1_073_741_824.;
        let amount = |used, of| Amount { used, of };
        let usage = UsageByName::from([
            (
                (Some("prod".into()), "web".into()),
                [amount(2., Some(8.)), amount(GI, Some(4. * GI))],
            ),
            (
                (Some("dev".into()), "api".into()),
                [amount(0.001, Some(8.)), amount(4. * GI, Some(4. * GI))],
            ),
        ]);
        let mut table = Table::parse(PODS, true).unwrap();
        table.add_usage(&usage);
        let names: Vec<_> = table.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names[3..7], ["CPU", "%CPU", "MEM", "%MEM"]);
        assert_eq!(table.rows[0].cells[3..7], ["2/8", "25%", "1Gi/4Gi", "25%"]);
        assert_eq!(
            table.rows[1].cells[3..7],
            ["1m/8", "<1%", "4Gi/4Gi", "100%"]
        );
    }

    #[test]
    fn shows_all_that_there_is() {
        let amount = |used, of| Amount { used, of };
        assert_eq!(cell(amount(1.5, Some(4.)), format_cpu), "1.5/4");
        assert_eq!(cell(amount(0.25, None), format_cpu), "250m");
        assert_eq!(
            cell(amount(1_073_741_824., Some(4_294_967_296.)), format_memory),
            "1Gi/4Gi"
        );
    }

    #[test]
    fn filters_by_every_term() {
        let table = Table::parse(PODS, true).unwrap();
        assert!(table.rows[0].matches("WEB prod"));
        assert!(!table.rows[0].matches("web dev"));
        assert!(table.rows[0].matches(""));
        assert!(table.rows[0].matches("!dev web"));
        assert!(!table.rows[0].matches("!WEB"));
        assert!(table.rows[0].matches("!"));
    }
}
