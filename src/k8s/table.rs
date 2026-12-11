use std::cmp::Ordering;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortOrder {
    pub column: String,
    pub descending: bool,
}

impl Row {
    /// Whether every whitespace-separated term of `filter` occurs in some cell.
    pub fn matches(&self, filter: &str) -> bool {
        filter.split_whitespace().all(|term| {
            let term = term.to_lowercase();
            self.cells
                .iter()
                .any(|cell| cell.to_lowercase().contains(&term))
        })
    }
}

impl Table {
    /// Parses a `Table` response, or a plain list from servers that cannot print tables.
    pub fn parse(json: &str, with_namespace: bool) -> serde_json::Result<Self> {
        let response: Response = serde_json::from_str(json)?;
        let mut table = if response.kind == "Table" {
            Self {
                columns: response
                    .column_definitions
                    .into_iter()
                    .map(|column| Column {
                        name: column.name.to_uppercase(),
                        wide: column.priority > 0,
                    })
                    .collect(),
                rows: response
                    .rows
                    .into_iter()
                    .map(|row| Row {
                        name: row.object.metadata.name,
                        namespace: row.object.metadata.namespace,
                        cells: row.cells.iter().map(cell_text).collect(),
                    })
                    .collect(),
            }
        } else {
            Self {
                columns: vec![Column {
                    name: "NAME".into(),
                    wide: false,
                }],
                rows: response
                    .items
                    .into_iter()
                    .map(|item| Row {
                        cells: vec![item.metadata.name.clone()],
                        name: item.metadata.name,
                        namespace: item.metadata.namespace,
                    })
                    .collect(),
            }
        };
        if with_namespace {
            table.columns.insert(
                0,
                Column {
                    name: "NAMESPACE".into(),
                    wide: false,
                },
            );
            for row in &mut table.rows {
                row.cells
                    .insert(0, row.namespace.clone().unwrap_or_default());
            }
        }
        Ok(table)
    }

    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|column| column.name == name)
    }

    /// Sorts rows, breaking ties by namespace and name so refreshes keep a stable order.
    pub fn sort(&mut self, order: Option<&SortOrder>) {
        let column = order.and_then(|order| Some((self.column(&order.column)?, order.descending)));
        self.rows.sort_by(|a, b| {
            let primary = column.map_or(Ordering::Equal, |(ix, descending)| {
                let ordering = compare_cells(cell(a, ix), cell(b, ix));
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

fn compare_cells(a: &str, b: &str) -> Ordering {
    match (sort_number(a), sort_number(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        _ => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

/// The number a cell sorts by: a plain number, a ratio such as `1/2`, or an age such as `5d3h`.
fn sort_number(cell: &str) -> Option<f64> {
    // Restart counts look like `3 (5m ago)`.
    let cell = cell.split(" (").next()?.trim();
    if let Ok(number) = cell.parse() {
        return Some(number);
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

fn cell_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.replace('\n', " "),
        other => other.to_string(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    #[serde(default)]
    kind: String,
    #[serde(default, deserialize_with = "null_to_default")]
    column_definitions: Vec<ColumnDefinition>,
    #[serde(default, deserialize_with = "null_to_default")]
    rows: Vec<ResponseRow>,
    #[serde(default, deserialize_with = "null_to_default")]
    items: Vec<Object>,
}

#[derive(Deserialize)]
struct ColumnDefinition {
    name: String,
    #[serde(default)]
    priority: i32,
}

#[derive(Deserialize)]
struct ResponseRow {
    cells: Vec<Value>,
    #[serde(default, deserialize_with = "null_to_default")]
    object: Object,
}

#[derive(Default, Deserialize)]
struct Object {
    #[serde(default)]
    metadata: Metadata,
}

#[derive(Default, Deserialize)]
struct Metadata {
    #[serde(default)]
    name: String,
    namespace: Option<String>,
}

fn null_to_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PODS: &str = r#"{"kind":"Table",
        "columnDefinitions":[{"name":"Name","priority":0},{"name":"Restarts","priority":0},
            {"name":"Age","priority":0},{"name":"IP","priority":1}],
        "rows":[
            {"cells":["web",10,"5d3h","10.0.0.1"],"object":{"metadata":{"name":"web","namespace":"prod"}}},
            {"cells":["api","9 (5m ago)","45s",null],"object":{"metadata":{"name":"api","namespace":"dev"}}}]}"#;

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
    fn parses_table_with_namespace_column() {
        let table = Table::parse(PODS, true).unwrap();
        let columns: Vec<_> = table.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(columns, ["NAMESPACE", "NAME", "RESTARTS", "AGE", "IP"]);
        assert!(table.columns[4].wide);
        assert_eq!(
            table.rows[0].cells,
            ["prod", "web", "10", "5d3h", "10.0.0.1"]
        );
        assert_eq!(table.rows[1].cells[4], "");
    }

    #[test]
    fn parses_empty_tables_and_plain_lists() {
        let empty = r#"{"kind":"Table","columnDefinitions":[],"rows":null}"#;
        assert!(Table::parse(empty, false).unwrap().rows.is_empty());

        let list = r#"{"kind":"NodeMetricsList","items":[{"metadata":{"name":"n1"}}]}"#;
        let table = Table::parse(list, false).unwrap();
        assert_eq!(table.rows[0].cells, ["n1"]);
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
    fn filters_by_every_term() {
        let table = Table::parse(PODS, true).unwrap();
        assert!(table.rows[0].matches("WEB prod"));
        assert!(!table.rows[0].matches("web dev"));
        assert!(table.rows[0].matches(""));
    }

    #[test]
    fn parses_ages() {
        assert_eq!(parse_age("1m30s"), Some(90.0));
        assert_eq!(parse_age("2d"), Some(172_800.0));
        assert_eq!(parse_age("web"), None);
        assert_eq!(parse_age(""), None);
    }
}
