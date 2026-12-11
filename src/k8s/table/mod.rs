mod parse;
mod sort;

pub use sort::SortOrder;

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

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub namespace: Option<String>,
    pub cells: Vec<String>,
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

impl Table {
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|column| column.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::parse::tests::PODS;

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
