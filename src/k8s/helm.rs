//! Helm releases, through the user's own `helm`.

use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use k8s_openapi::jiff::{Timestamp, fmt::strtime};
use serde::Deserialize;
use tokio::process::Command;

use super::{
    Change, Cluster, ListQuery, ObjectRef, Resource,
    age::age,
    kubeconfig,
    kubectl::helm,
    table::{Column, Row, Table},
};

/// As long as `kubectl` may take; an upgrade that hangs is not waited for.
const TIMEOUT: Duration = Duration::from_secs(60);
const COLUMNS: [&str; 6] = ["NAME", "REVISION", "STATUS", "CHART", "APP VERSION", "AGE"];

impl Resource {
    /// The releases of Helm charts, which are not a resource of the cluster.
    pub fn releases() -> Self {
        Self {
            group: "helm.sh".into(),
            version: "v3".into(),
            plural: "releases".into(),
            singular: "release".into(),
            kind: "Release".into(),
            short_names: vec!["helm".into()],
            namespaced: true,
        }
    }

    pub fn is_releases(&self) -> bool {
        self.qualified_name() == "releases.helm.sh"
    }

    /// The revisions of one release, each named `release/revision`.
    pub fn revisions() -> Self {
        Self {
            plural: "revisions".into(),
            singular: "revision".into(),
            kind: "Revision".into(),
            short_names: Vec::new(),
            ..Self::releases()
        }
    }

    pub fn is_revisions(&self) -> bool {
        self.qualified_name() == "revisions.helm.sh"
    }

    /// Whether it is of Helm rather than of the cluster.
    pub fn is_helm(&self) -> bool {
        self.group == "helm.sh"
    }
}

/// The release and the revision that a revision is named after.
fn release_and_revision(object: &ObjectRef) -> Option<(&str, &str)> {
    object
        .resource
        .is_revisions()
        .then(|| object.name.rsplit_once('/'))
        .flatten()
}

impl Cluster {
    pub(super) async fn releases(&self, query: &ListQuery, now: Timestamp) -> Result<Table> {
        // Those that are being changed too, but not those that were replaced; `--all` is gone in
        // Helm 4.
        let mut args = vec![
            "list",
            "--output=json",
            "--time-format=2006-01-02T15:04:05Z07:00",
            "--deployed",
            "--failed",
            "--pending",
            "--uninstalling",
        ];
        let namespace = query.namespace.as_deref();
        if namespace.is_none() {
            args.push("--all-namespaces");
        }
        let json = self.helm(namespace, &args).await?;
        release_table(&json, namespace.is_none(), now)
    }

    /// The revisions of `release`, the last first.
    pub(super) async fn revisions(&self, query: &ListQuery, now: Timestamp) -> Result<Table> {
        let release = query.release.as_deref().unwrap_or_default();
        let args = ["history", release, "--output=json", "--max=100"];
        let json = self.helm(query.namespace.as_deref(), &args).await?;
        revision_table(&json, release, query.namespace.as_deref(), now)
    }

    /// How a release is, with its notes and the revisions before it.
    pub(super) async fn describe_release(&self, object: &ObjectRef) -> Result<String> {
        let namespace = object.namespace.as_deref();
        if let Some((release, revision)) = release_and_revision(object) {
            let revision = format!("--revision={revision}");
            return self.helm(namespace, &["status", release, &revision]).await;
        }
        let name = object.name.as_str();
        let (status, history) = (["status", name], ["history", name, "--max=20"]);
        let (status, history) = tokio::join!(
            self.helm(namespace, &status),
            self.helm(namespace, &history),
        );
        let mut text = status?;
        if let Ok(history) = history {
            text = format!("{}\n\nHISTORY:\n{history}", text.trim_end());
        }
        Ok(text)
    }

    /// The values that the release was installed or upgraded with.
    pub(super) async fn release_values(&self, object: &ObjectRef) -> Result<String> {
        if let Some((release, revision)) = release_and_revision(object) {
            let revision = format!("--revision={revision}");
            let args = ["get", "values", release, &revision, "--output=yaml"];
            return self.helm(object.namespace.as_deref(), &args).await;
        }
        let args = ["get", "values", object.name.as_str(), "--output=yaml"];
        self.helm(object.namespace.as_deref(), &args).await
    }

    pub(super) async fn change_release(
        &self,
        object: &ObjectRef,
        change: Change,
    ) -> Result<String> {
        let mut name = object.name.as_str();
        let revision;
        let args: Vec<&str> = match change {
            // To the revision itself, whatever was typed.
            Change::Rollback(_) if let Some((release, to)) = release_and_revision(object) => {
                (name, revision) = (release, to.to_string());
                vec!["rollback", name, &revision]
            }
            Change::Delete if !object.resource.is_revisions() => vec!["uninstall", name],
            Change::Rollback(to) => {
                // Helm takes 0 for the one before.
                revision = to.to_string();
                vec!["rollback", name, &revision]
            }
            _ => bail!("Helm releases cannot be changed that way"),
        };
        self.helm(object.namespace.as_deref(), &args).await
    }

    async fn helm(&self, namespace: Option<&str>, args: &[&str]) -> Result<String> {
        let mut command = Command::new(helm());
        command
            .env("KUBECONFIG", kubeconfig::files().variable(self.context()))
            .args(args)
            .arg(format!("--kube-context={}", self.context()))
            .args(namespace.map(|namespace| format!("--namespace={namespace}")))
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        let output = tokio::time::timeout(TIMEOUT, command.output())
            .await
            .context("helm timed out")?
            .context("cannot run helm, which has to be installed for Helm releases")?;
        if !output.status.success() {
            bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

#[derive(Deserialize)]
struct Release {
    name: String,
    namespace: String,
    revision: String,
    updated: String,
    status: String,
    chart: String,
    app_version: String,
}

fn release_table(json: &str, with_namespace: bool, now: Timestamp) -> Result<Table> {
    let releases: Vec<Release> = serde_json::from_str(json)?;
    let names = with_namespace
        .then_some("NAMESPACE")
        .into_iter()
        .chain(COLUMNS);
    let columns = names
        .map(|name| Column {
            name: name.into(),
            wide: false,
        })
        .collect();
    let rows = releases
        .into_iter()
        .map(|release| {
            let updated = strtime::parse("%Y-%m-%dT%H:%M:%S%:z", &release.updated)
                .and_then(|time| time.to_timestamp());
            let age = updated.map_or_else(
                |_| String::new(),
                |updated| age(now.as_second() - updated.as_second()),
            );
            let mut cells = Vec::new();
            if with_namespace {
                cells.push(release.namespace.clone());
            }
            cells.extend([
                release.name.clone(),
                release.revision,
                release.status,
                release.chart,
                release.app_version,
                age,
            ]);
            Row {
                name: release.name,
                namespace: Some(release.namespace),
                cells,
                ..Default::default()
            }
        })
        .collect();
    Ok(Table { columns, rows })
}

#[derive(Deserialize)]
struct Revision {
    revision: u32,
    updated: String,
    status: String,
    chart: String,
    app_version: String,
    #[serde(default)]
    description: String,
}

fn revision_table(
    json: &str,
    release: &str,
    namespace: Option<&str>,
    now: Timestamp,
) -> Result<Table> {
    let mut revisions: Vec<Revision> = serde_json::from_str(json)?;
    revisions.reverse();
    let names = [
        "REVISION",
        "STATUS",
        "CHART",
        "APP VERSION",
        "AGE",
        "DESCRIPTION",
    ];
    let columns = names
        .map(|name| Column {
            name: name.into(),
            wide: false,
        })
        .into();
    let rows = revisions
        .into_iter()
        .map(|revision| {
            // Helm writes its own time here, such as 2026-12-12T20:44:49.123+08:00.
            let updated = revision.updated.parse::<Timestamp>();
            let age = updated.map_or_else(
                |_| String::new(),
                |updated| age(now.as_second() - updated.as_second()),
            );
            Row {
                name: format!("{release}/{}", revision.revision),
                namespace: namespace.map(Into::into),
                cells: vec![
                    revision.revision.to_string(),
                    revision.status,
                    revision.chart,
                    revision.app_version,
                    age,
                    revision.description,
                ],
                ..Default::default()
            }
        })
        .collect();
    Ok(Table { columns, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_revisions() {
        let json = r#"[{"revision":1,"updated":"2026-12-12T20:44:49.474838+08:00",
            "status":"superseded","chart":"tiny-0.1.0","app_version":"1.16.0",
            "description":"Install complete"},
            {"revision":2,"updated":"2026-12-12T20:45:49+08:00","status":"deployed",
            "chart":"tiny-0.1.0","app_version":"1.16.0","description":"Rollback to 1"}]"#;
        let now: Timestamp = "2026-12-12T12:46:49Z".parse().unwrap();
        let table = revision_table(json, "hello", Some("web"), now).unwrap();
        assert_eq!(table.rows[0].name, "hello/2");
        assert_eq!(
            table.rows[0].cells,
            [
                "2",
                "deployed",
                "tiny-0.1.0",
                "1.16.0",
                "60s",
                "Rollback to 1"
            ]
        );
        assert_eq!(table.rows[1].cells[4], "2m");
    }

    #[test]
    fn lists_releases() {
        let json = r#"[{"name":"hello","namespace":"web","revision":"2",
            "updated":"2026-12-12T17:39:53+08:00","status":"deployed","chart":"hello-0.1.0",
            "app_version":"1.16.0"}]"#;
        let now: Timestamp = "2026-12-12T09:42:53Z".parse().unwrap();
        let table = release_table(json, true, now).unwrap();
        let names: Vec<_> = table
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "NAMESPACE",
                "NAME",
                "REVISION",
                "STATUS",
                "CHART",
                "APP VERSION",
                "AGE"
            ]
        );
        assert_eq!(
            table.rows[0].cells,
            [
                "web",
                "hello",
                "2",
                "deployed",
                "hello-0.1.0",
                "1.16.0",
                "3m"
            ]
        );
        assert_eq!(table.rows[0].namespace.as_deref(), Some("web"));
        assert_eq!(release_table(json, false, now).unwrap().columns.len(), 6);
    }
}
