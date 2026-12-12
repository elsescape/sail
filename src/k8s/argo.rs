//! What Argo CD applications manage.

use anyhow::Result;
use serde::Deserialize;

use super::{
    Cluster, Resource,
    table::{Column, Row, Table, parse::null_to_default},
};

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
}
