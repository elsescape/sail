pub(super) mod parse;
mod sort;

pub use sort::SortOrder;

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
        let columns = USAGE_COLUMNS.map(|name| Column {
            name: name.into(),
            wide: false,
        });
        self.columns.splice(at..at, columns);
        for row in &mut self.rows {
            let used = usage.get(&(row.namespace.clone(), row.name.clone()));
            let cells = match used {
                Some(&[cpu, memory]) => [cell(cpu, format_cpu), cell(memory, format_memory)],
                None => Default::default(),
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
