use std::cmp::Ordering;

use super::{Row, Table, USAGE_COLUMNS};
use crate::k8s::quantity::parse_quantity;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortOrder {
    pub column: String,
    pub descending: bool,
}

impl Table {
    /// Sorts rows, breaking ties by namespace and name so refreshes keep a stable order.
    pub fn sort(&mut self, order: Option<&SortOrder>) {
        let column = order.and_then(|order| Some((self.column(&order.column)?, order.descending)));
        let is_usage = order.is_some_and(|order| USAGE_COLUMNS.contains(&order.column.as_str()));
        let compare = if is_usage {
            compare_amounts
        } else {
            compare_cells
        };
        self.rows.sort_by(|a, b| {
            let primary = column.map_or(Ordering::Equal, |(ix, descending)| {
                let ordering = compare(cell(a, ix), cell(b, ix));
                if descending {
                    ordering.reverse()
                } else {
                    ordering
                }
            });
            primary
                .then_with(|| a.namespace.cmp(&b.namespace))
                .then_with(|| a.name.cmp(&b.name))
        });
    }
}

fn cell(row: &Row, ix: usize) -> &str {
    row.cells.get(ix).map_or("", String::as_str)
}

/// Compares amounts such as `<1m`, `64Mi` or `1Gi/4Gi` by what is used. Unknown ones are the
/// least.
fn compare_amounts(a: &str, b: &str) -> Ordering {
    let amount = |cell: &str| match cell.split('/').next().unwrap_or_default() {
        "<1m" => 0.0005,
        cell => parse_quantity(cell).unwrap_or(-1.),
    };
    amount(a).total_cmp(&amount(b))
}

/// Compares numbers as such, and puts them before any text. Comparing some pairs as numbers and
/// others as text would be no order at all, which makes sorting panic.
fn compare_cells(a: &str, b: &str) -> Ordering {
    match (sort_number(a), sort_number(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

/// The number a cell sorts by: a plain number, a ratio such as `1/2`, or an age such as `5d3h`.
fn sort_number(cell: &str) -> Option<f64> {
    // Restart counts look like `3 (5m ago)`.
    let cell = cell.split(" (").next()?.trim();
    if let Ok(number) = cell.parse() {
        return Some(number);
    }
    if let Some(percent) = cell.strip_suffix('%') {
        return if percent == "<1" {
            Some(0.5)
        } else {
            percent.parse().ok()
        };
    }
    if let Some((numerator, denominator)) = cell.split_once('/') {
        let (numerator, denominator): (f64, f64) =
            (numerator.parse().ok()?, denominator.parse().ok()?);
        return Some(if denominator == 0.0 {
            1.0
        } else {
            numerator / denominator
        });
    }
    parse_age(cell)
}

fn parse_age(age: &str) -> Option<f64> {
    let mut seconds = 0.0;
    let mut digits = String::new();
    for ch in age.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
            continue;
        }
        let unit = match ch {
            's' => 1.0,
            'm' => 60.0,
            'h' => 3600.0,
            'd' => 86400.0,
            'y' => 365.0 * 86400.0,
            _ => return None,
        };
        seconds += digits.parse::<f64>().ok()? * unit;
        digits.clear();
    }
    (digits.is_empty() && !age.is_empty()).then_some(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::k8s::table::parse::tests::PODS;

    fn names(table: &Table) -> Vec<&str> {
        table.rows.iter().map(|row| row.name.as_str()).collect()
    }

    fn order(column: &str, descending: bool) -> SortOrder {
        SortOrder {
            column: column.into(),
            descending,
        }
    }

    #[test]
    fn sorts_numbers_ages_and_names() {
        let mut table = Table::parse(PODS, false).unwrap();
        table.sort(Some(&order("RESTARTS", false)));
        assert_eq!(names(&table), ["api", "web"]);
        table.sort(Some(&order("AGE", true)));
        assert_eq!(names(&table), ["web", "api"]);
        table.sort(Some(&order("NAME", false)));
        assert_eq!(names(&table), ["api", "web"]);
        table.sort(None);
        assert_eq!(names(&table), ["api", "web"]);
    }

    #[test]
    fn parses_ages() {
        assert_eq!(parse_age("1m30s"), Some(90.0));
        assert_eq!(parse_age("2d"), Some(172_800.0));
        assert_eq!(parse_age("web"), None);
        assert_eq!(parse_age(""), None);
    }

    #[test]
    fn sorts_any_mix_of_numbers_and_text() {
        let cells = [
            "10", "9", "5x", "", "<none>", "1/0", "3d", "nan", "inf", "-1", "é", "a",
        ];
        let names: Vec<String> = (0..60)
            .map(|ix| match ix % 4 {
                0 => format!("{ix}"),
                1 => format!("{ix}x"),
                2 => cells[ix % cells.len()].into(),
                _ => format!("{}d", ix * 7 % 101),
            })
            .collect();
        for a in &names {
            for b in &names {
                for c in &names {
                    let (ab, bc) = (compare_cells(a, b), compare_cells(b, c));
                    if ab == bc {
                        assert_eq!(compare_cells(a, c), ab, "{a:?} {b:?} {c:?}");
                    }
                }
            }
        }
    }
}
