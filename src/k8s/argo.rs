//! What Argo CD applications manage.

use anyhow::Result;
use serde::Deserialize;

use super::{
    Cluster, Resource,
    table::{Column, Row, Table, parse::null_to_default},
};

/// The column of what has gone wrong with applications.
pub const ERRORS: &str = "ERROR";

const COLUMNS: [&str; 5] = ["KIND", "NAMESPACE", "NAME", "SYNC STATUS", "HEALTH STATUS"];

impl Resource {
    /// The objects of all kinds that an Argo CD application manages, as one list.
    pub fn managed() -> Self {
        Self {
            group: "argoproj.io".into(),
            version: "v1alpha1".into(),
            plural: "resources".into(),
            singular: "resource".into(),
            kind: "Resource".into(),
            short_names: Vec::new(),
            namespaced: true,
        }
    }

    pub fn is_managed(&self) -> bool {
        self.qualified_name() == "resources.argoproj.io"
    }
}

impl Cluster {
    /// What the application `name` in `namespace` manages, as its status says.
    pub(super) async fn managed(&self, namespace: Option<&str>, name: &str) -> Result<Table> {
        let applications = Resource {
            plural: "applications".into(),
            ..Resource::managed()
        };
        let path = format!("{}/{name}", applications.list_path(namespace));
        managed_table(&self.get_json(&path).await?)
    }
}

#[derive(Deserialize)]
struct Application {
    #[serde(default)]
    status: Status,
}

#[derive(Default, Deserialize)]
struct Status {
    #[serde(default, deserialize_with = "null_to_default")]
    resources: Vec<Managed>,
}

#[derive(Deserialize)]
struct Managed {
    #[serde(default)]
    group: String,
    kind: String,
    namespace: Option<String>,
    name: String,
    #[serde(default)]
    status: String,
    health: Option<Health>,
}

#[derive(Deserialize)]
struct Health {
    #[serde(default)]
    status: String,
}

/// A list of objects, of which only their status matters.
#[derive(Deserialize)]
#[serde(bound = "T: Default + Deserialize<'de>")]
struct List<T> {
    #[serde(default, deserialize_with = "null_to_default")]
    items: Vec<Item<T>>,
}

#[derive(Deserialize)]
#[serde(bound = "T: Default + Deserialize<'de>")]
struct Item<T> {
    metadata: ItemMetadata,
    #[serde(default)]
    status: T,
}

#[derive(Deserialize)]
struct ItemMetadata {
    name: String,
    namespace: Option<String>,
}

impl<T: Default + for<'de> Deserialize<'de>> List<T> {
    fn parse(json: &str) -> Result<Self> {
        Ok(serde_json::from_str(json)?)
    }

    /// The status of the object of `row`, if it is in the list.
    fn status_of(&self, row: &Row) -> Option<&T> {
        self.items
            .iter()
            .find(|item| item.metadata.name == row.name && item.metadata.namespace == row.namespace)
            .map(|item| &item.status)
    }
}

#[derive(Default, Deserialize)]
struct SetStatus {
    #[serde(default, deserialize_with = "null_to_default")]
    resources: Vec<serde_json::Value>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApplicationStatus {
    #[serde(default, deserialize_with = "null_to_default")]
    conditions: Vec<Condition>,
    operation_state: Option<Operation>,
}

#[derive(Deserialize)]
struct Condition {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct Operation {
    #[serde(default)]
    phase: String,
    #[serde(default)]
    message: String,
}

impl ApplicationStatus {
    /// What has gone wrong with the application, in short.
    fn errors(&self) -> String {
        let conditions = self
            .conditions
            .iter()
            .filter(|condition| condition.kind.ends_with("Error"))
            .map(|condition| short(&condition.message));
        let operation = self
            .operation_state
            .iter()
            .filter(|operation| matches!(operation.phase.as_str(), "Failed" | "Error"))
            .map(|operation| format!("sync failed: {}", short(&operation.message)));
        conditions.chain(operation).collect::<Vec<_>>().join("; ")
    }
}

/// The part of an Argo CD message that says what is wrong, on one line.
fn short(message: &str) -> String {
    let message = message.rsplit("desc = ").next().unwrap_or(message);
    message.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Table {
    /// Inserts a column `name`, right after the names, of `cells` in the order of the rows.
    fn insert_column(&mut self, name: &str, cells: Vec<String>) {
        let at = self.column("NAME").map_or(self.columns.len(), |ix| ix + 1);
        self.push_column_at(at, name, cells);
    }

    fn push_column_at(&mut self, at: usize, name: &str, cells: Vec<String>) {
        let column = Column {
            name: name.into(),
            wide: false,
        };
        self.columns.insert(at, column);
        for (row, cell) in self.rows.iter_mut().zip(cells) {
            let at = at.min(row.cells.len());
            row.cells.insert(at, cell);
        }
    }

    /// Adds which application set made each application, if any did.
    pub(super) fn add_application_sets(&mut self) {
        let sets: Vec<String> = (self.rows.iter())
            .map(|row| {
                let owner = row
                    .owners
                    .iter()
                    .find_map(|owner| owner.strip_prefix("ApplicationSet/"));
                owner.unwrap_or_default().to_string()
            })
            .collect();
        if sets.iter().any(|set| !set.is_empty()) {
            self.insert_column("APPLICATIONSET", sets);
        }
    }

    /// Adds what has gone wrong with each application in `json`, the list of them, if anything
    /// has with any.
    pub(super) fn add_application_errors(&mut self, json: &str) -> Result<()> {
        let applications = List::<ApplicationStatus>::parse(json)?;
        let errors: Vec<String> = (self.rows.iter())
            .map(|row| {
                applications
                    .status_of(row)
                    .map(ApplicationStatus::errors)
                    .unwrap_or_default()
            })
            .collect();
        if errors.iter().any(|error| !error.is_empty()) {
            self.push_column_at(self.columns.len(), ERRORS, errors);
        }
        Ok(())
    }

    /// Adds how many applications each set in `json`, the list of them, has made.
    pub(super) fn add_application_counts(&mut self, json: &str) -> Result<()> {
        let sets = List::<SetStatus>::parse(json)?;
        let counts = (self.rows.iter())
            .map(|row| {
                let count = sets.status_of(row).map(|set| set.resources.len());
                count.map_or_else(String::new, |count| count.to_string())
            })
            .collect();
        self.insert_column("APPLICATIONS", counts);
        Ok(())
    }
}

fn managed_table(json: &str) -> Result<Table> {
    let application: Application = serde_json::from_str(json)?;
    let columns: Vec<_> = COLUMNS
        .map(|name| Column {
            name: name.into(),
            wide: false,
        })
        .into();
    let rows = application
        .status
        .resources
        .into_iter()
        .map(|managed| Row {
            cells: vec![
                managed.kind.clone(),
                managed.namespace.clone().unwrap_or_default(),
                managed.name.clone(),
                managed.status,
                managed
                    .health
                    .map(|health| health.status)
                    .unwrap_or_default(),
            ],
            name: managed.name,
            namespace: managed.namespace.filter(|namespace| !namespace.is_empty()),
            owners: Vec::new(),
            kind: Some((managed.group, managed.kind)),
            created: None,
        })
        .collect();
    let mut table = Table { columns, rows };
    // Argo CD 3 keeps the health of each elsewhere, unless told to.
    if table.rows.iter().all(|row| row.cells[4].is_empty()) {
        table.columns.pop();
        for row in &mut table.rows {
            row.cells.pop();
        }
    }
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_what_is_managed() {
        let json = r#"{"status":{"resources":[
            {"version":"v1","kind":"Service","namespace":"web","name":"ui","status":"Synced",
                "health":{"status":"Healthy"}},
            {"group":"apps","version":"v1","kind":"Deployment","namespace":"web","name":"ui",
                "status":"OutOfSync","health":{"status":"Missing"}},
            {"group":"rbac.authorization.k8s.io","version":"v1","kind":"ClusterRole","name":"r",
                "status":"Synced"}]}}"#;
        let table = managed_table(json).unwrap();
        assert_eq!(
            table.rows[1].cells,
            ["Deployment", "web", "ui", "OutOfSync", "Missing"]
        );
        assert_eq!(
            table.rows[1].kind,
            Some(("apps".into(), "Deployment".into()))
        );
        assert_eq!(table.rows[2].namespace, None);
        assert_eq!(table.rows[2].cells[4], "");
        assert!(managed_table(r#"{"status":{}}"#).unwrap().rows.is_empty());
        let unknown = r#"{"status":{"resources":[{"kind":"Service","name":"ui"}]}}"#;
        assert_eq!(managed_table(unknown).unwrap().columns.len(), 4);
    }

    #[test]
    fn counts_the_applications_of_sets() {
        let table = r#"{"kind":"Table","columnDefinitions":[{"name":"Name"},{"name":"Age"}],
            "rows":[{"cells":["a","1d"],"object":{"metadata":{"name":"a","namespace":"argocd"}}},
                {"cells":["b","2d"],"object":{"metadata":{"name":"b","namespace":"argocd"}}}]}"#;
        let sets = r#"{"items":[
            {"metadata":{"name":"a","namespace":"argocd"},
                "status":{"resources":[{"name":"a-1"},{"name":"a-2"}]}},
            {"metadata":{"name":"b","namespace":"argocd"}}]}"#;
        let mut table = Table::parse(table, false).unwrap();
        table.add_application_counts(sets).unwrap();
        assert_eq!(table.rows[0].cells, ["a", "2", "1d"]);
        assert_eq!(table.rows[1].cells, ["b", "0", "2d"]);
    }

    #[test]
    fn tells_what_went_wrong_with_applications() {
        let table = r#"{"kind":"Table","columnDefinitions":[{"name":"Name"},{"name":"Sync Status"}],
            "rows":[{"cells":["a","Unknown"],"object":{"metadata":{"name":"a"}}},
                {"cells":["b","Synced"],"object":{"metadata":{"name":"b"}}},
                {"cells":["c","Synced"],"object":{"metadata":{"name":"c"}}}]}"#;
        let applications = r#"{"items":[
            {"metadata":{"name":"a"},"status":{"conditions":[
                {"type":"ComparisonError","message":"Failed to load: rpc error: code = Unknown desc = app path\n does not exist"},
                {"type":"OrphanedResourceWarning","message":"orphans"}]}},
            {"metadata":{"name":"b"},"status":{"operationState":{"phase":"Failed","message":"one or more objects failed"}}},
            {"metadata":{"name":"c"},"status":{"operationState":{"phase":"Succeeded","message":"done"}}}]}"#;
        let mut table = Table::parse(table, false).unwrap();
        table.add_application_errors(applications).unwrap();
        assert_eq!(table.rows[0].cells[2], "app path does not exist");
        assert_eq!(
            table.rows[1].cells[2],
            "sync failed: one or more objects failed"
        );
        assert_eq!(table.rows[2].cells[2], "");
        let mut fine = Table::parse(table_json_fine(), false).unwrap();
        fine.add_application_errors(r#"{"items":[]}"#).unwrap();
        assert_eq!(fine.columns.len(), 1);
    }

    fn table_json_fine() -> &'static str {
        r#"{"kind":"Table","columnDefinitions":[{"name":"Name"}],
            "rows":[{"cells":["a"],"object":{"metadata":{"name":"a"}}}]}"#
    }

    #[test]
    fn tells_which_set_made_an_application() {
        let json = r#"{"kind":"Table","columnDefinitions":[{"name":"Name"},{"name":"Sync Status"}],
            "rows":[
                {"cells":["a","Synced"],"object":{"metadata":{"name":"a","ownerReferences":[
                    {"apiVersion":"argoproj.io/v1alpha1","kind":"ApplicationSet","name":"set"}]}}},
                {"cells":["b","Synced"],"object":{"metadata":{"name":"b"}}}]}"#;
        let mut table = Table::parse(json, false).unwrap();
        table.add_application_sets();
        assert_eq!(table.rows[0].cells, ["a", "set", "Synced"]);
        assert_eq!(table.rows[1].cells, ["b", "", "Synced"]);
        let mut none =
            Table::parse(json.replace("ApplicationSet", "Other").as_str(), false).unwrap();
        none.add_application_sets();
        assert_eq!(none.columns.len(), 2);
    }
}
