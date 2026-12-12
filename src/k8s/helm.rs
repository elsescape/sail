//! Helm releases, through the user's own `helm`.

use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use k8s_openapi::jiff::{Timestamp, fmt::strtime};
use serde::Deserialize;
use tokio::process::Command;

use super::{
    Change, Cluster, ListQuery, ObjectRef, Resource,
    age::age,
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

    /// How a release is, with its notes and the revisions before it.
    pub(super) async fn describe_release(&self, object: &ObjectRef) -> Result<String> {
        let namespace = object.namespace.as_deref();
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
        let args = ["get", "values", object.name.as_str(), "--output=yaml"];
        self.helm(object.namespace.as_deref(), &args).await
    }

    pub(super) async fn change_release(
        &self,
        object: &ObjectRef,
        change: Change,
    ) -> Result<String> {
        let name = object.name.as_str();
        let revision;
        let args: Vec<&str> = match change {
            Change::Delete => vec!["uninstall", name],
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

#[cfg(test)]
mod tests {
    use super::*;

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
