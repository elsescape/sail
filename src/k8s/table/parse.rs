use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::{Column, Row, Table};

/// A list, with what is needed to watch it for changes.
pub(in crate::k8s) struct Listed {
    pub table: Table,
    /// Where to start watching from, if the server printed a table that can be watched.
    pub resource_version: Option<String>,
}

/// One line of a watch.
#[derive(Debug, PartialEq)]
pub(in crate::k8s) enum WatchEvent {
    Changed(Vec<Row>),
    Deleted(Vec<Row>),
    /// Says only how far the watch got.
    Bookmark,
    /// The watch is over, and the list has to be read again.
    Error(String),
}

impl Table {
    /// Parses a `Table` response, or a plain list from servers that cannot print tables.
    pub fn parse(json: &str, with_namespace: bool) -> serde_json::Result<Self> {
        Ok(Self::parse_list(json, with_namespace)?.table)
    }

    pub(in crate::k8s) fn parse_list(
        json: &str,
        with_namespace: bool,
    ) -> serde_json::Result<Listed> {
        let response: Response = serde_json::from_str(json)?;
        let resource_version = response
            .metadata
            .resource_version
            .clone()
            .filter(|_| response.kind == "Table");
        Ok(Listed {
            table: Self::from_response(response, with_namespace),
            resource_version,
        })
    }

    fn from_response(response: Response, with_namespace: bool) -> Self {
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
                        created: row
                            .object
                            .metadata
                            .created
                            .and_then(|created| created.parse().ok()),
                        name: row.object.metadata.name,
                        namespace: row.object.metadata.namespace,
                        cells: row.cells.iter().map(cell_text).collect(),
                        owners: row
                            .object
                            .metadata
                            .owners
                            .into_iter()
                            .map(|owner| format!("{}/{}", owner.kind, owner.name))
                            .collect(),
                        kind: None,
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
                        ..Default::default()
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
        table
    }
}

/// Reads a line of a watch of tables. Each change comes as a table of one row, and only the
/// first has the columns.
pub(in crate::k8s) fn parse_watch_event(
    line: &str,
    with_namespace: bool,
) -> serde_json::Result<WatchEvent> {
    #[derive(Deserialize)]
    struct Line {
        #[serde(rename = "type")]
        kind: String,
        object: Value,
    }
    let Line { kind, object } = serde_json::from_str(line)?;
    let rows = |object| -> serde_json::Result<Vec<Row>> {
        let response: Response = serde_json::from_value(object)?;
        Ok(Table::from_response(response, with_namespace).rows)
    };
    Ok(match kind.as_str() {
        "ADDED" | "MODIFIED" => WatchEvent::Changed(rows(object)?),
        "DELETED" => WatchEvent::Deleted(rows(object)?),
        "BOOKMARK" => WatchEvent::Bookmark,
        _ => WatchEvent::Error(
            object["message"]
                .as_str()
                .unwrap_or("the watch failed")
                .to_string(),
        ),
    })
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
    #[serde(default, deserialize_with = "null_to_default")]
    metadata: ListMetadata,
}

#[derive(Default, Deserialize)]
struct ListMetadata {
    #[serde(rename = "resourceVersion")]
    resource_version: Option<String>,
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
    #[serde(rename = "creationTimestamp")]
    created: Option<String>,
    #[serde(
        default,
        rename = "ownerReferences",
        deserialize_with = "null_to_default"
    )]
    owners: Vec<OwnerReference>,
}

#[derive(Deserialize)]
struct OwnerReference {
    kind: String,
    name: String,
}

pub(in crate::k8s) fn null_to_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub const PODS: &str = r#"{"kind":"Table",
        "columnDefinitions":[{"name":"Name","priority":0},{"name":"Restarts","priority":0},
            {"name":"Age","priority":0},{"name":"IP","priority":1}],
        "rows":[
            {"cells":["web",10,"5d3h","10.0.0.1"],"object":{"metadata":{"name":"web","namespace":"prod"}}},
            {"cells":["api","9 (5m ago)","45s",null],"object":{"metadata":{"name":"api","namespace":"dev"}}}]}"#;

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
}
