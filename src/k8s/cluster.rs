use std::{future::Future, process::Stdio, time::Duration};

use anyhow::{Context as _, Result, anyhow, bail};
use http::{Request, header::ACCEPT};
use k8s_openapi::jiff::Timestamp;
use kube::{Client, Config, config::KubeConfigOptions};
use tokio::process::Command;

use super::{
    CATALOG, Change, ListQuery, ObjectRef, Resource, ShellCommand, Table,
    container::container_table, kubectl::kubectl, resource::parse_discovery, secret::decode_secret,
    selector::parse_pod_selector,
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const KUBECTL_TIMEOUT: Duration = Duration::from_secs(60);
const LOG_LINES: usize = 500;

const TABLE: &str = "application/json;as=Table;v=v1;g=meta.k8s.io,application/json";
const DISCOVERY: &str = "application/json;g=apidiscovery.k8s.io;v=v2;as=APIGroupDiscoveryList,\
     application/json;g=apidiscovery.k8s.io;v=v2beta1;as=APIGroupDiscoveryList";

/// A connection to the cluster behind one kubeconfig context.
#[derive(Clone)]
pub struct Cluster {
    context: String,
    client: Client,
    default_namespace: String,
}

impl Cluster {
    pub async fn connect(context: String) -> Result<Self> {
        let options = KubeConfigOptions {
            context: Some(context.clone()),
            ..Default::default()
        };
        let config = Config::from_kubeconfig(&options)
            .await
            .context("cannot load kubeconfig context")?;
        let default_namespace = config.default_namespace.clone();
        let client = Client::try_from(config).map_err(describe_error)?;
        Ok(Self {
            context,
            client,
            default_namespace,
        })
    }

    pub fn default_namespace(&self) -> &str {
        &self.default_namespace
    }

    /// Lists every resource type the server can list.
    pub async fn discover(&self) -> Result<Vec<Resource>> {
        let (core, groups) =
            tokio::try_join!(self.get("/api", DISCOVERY), self.get("/apis", DISCOVERY))?;
        let mut resources = parse_discovery(&core)?;
        resources.extend(parse_discovery(&groups)?);
        Ok(resources)
    }

    pub async fn list(&self, resource: &Resource, query: &ListQuery) -> Result<Table> {
        if let Some(pod) = &query.pod {
            let pods = CATALOG[0].resource().list_path(query.namespace.as_deref());
            let json = self
                .get(&format!("{pods}/{pod}"), "application/json")
                .await?;
            return container_table(&json, Timestamp::now());
        }
        let json = self.get(&query.path(resource), TABLE).await?;
        let with_namespace = resource.namespaced && query.namespace.is_none();
        Table::parse(&json, with_namespace).context("unexpected list response")
    }

    pub async fn namespaces(&self) -> Result<Vec<String>> {
        let json = self.get("/api/v1/namespaces", TABLE).await?;
        let table = Table::parse(&json, false)?;
        Ok(table.rows.into_iter().map(|row| row.name).collect())
    }

    /// The label selector that finds the pods belonging to `object`.
    pub async fn pod_selector(&self, object: &ObjectRef) -> Result<String> {
        let json = self.get_object(object).await?;
        parse_pod_selector(&json)?
            .with_context(|| format!("{} does not select any pods", object.name))
    }

    /// The contents of a secret, decoded.
    pub async fn decode_secret(&self, object: &ObjectRef) -> Result<String> {
        decode_secret(&self.get_object(object).await?)
    }

    pub async fn describe(&self, object: &ObjectRef) -> Result<String> {
        self.kubectl(object, &["describe"], &[&object.slash_name()])
            .await
    }

    pub async fn yaml(&self, object: &ObjectRef) -> Result<String> {
        self.kubectl(object, &["get", "--output=yaml"], &[&object.slash_name()])
            .await
    }

    pub async fn logs(&self, object: &ObjectRef) -> Result<String> {
        let tail = format!("--tail={LOG_LINES}");
        let containers = object
            .container_flag()
            .unwrap_or_else(|| "--all-containers".into());
        self.kubectl(
            object,
            &["logs", &containers, &tail],
            &[&object.slash_name()],
        )
        .await
    }

    /// Changes `object`, and returns what `kubectl` says about it.
    pub async fn change(&self, object: &ObjectRef, change: Change) -> Result<String> {
        // Without a namespace, kubectl would silently pick one.
        if object.resource.namespaced && object.namespace.is_none() {
            bail!("the namespace of {} is unknown", object.name);
        }
        let args = change.kubectl_args();
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        self.kubectl(object, &args, &[&object.slash_name()]).await
    }

    /// What to run for a shell in a pod: bash if it has that, or else sh.
    pub fn shell(&self, object: &ObjectRef) -> ShellCommand {
        ShellCommand::new(&self.context, object)
    }

    async fn kubectl(&self, object: &ObjectRef, flags: &[&str], args: &[&str]) -> Result<String> {
        let mut command = Command::new(kubectl());
        command
            .args(flags)
            .arg(format!("--context={}", self.context))
            .args(
                object
                    .namespace
                    .as_ref()
                    .map(|namespace| format!("--namespace={namespace}")),
            )
            .arg("--")
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = tokio::time::timeout(KUBECTL_TIMEOUT, command.output())
            .await
            .context("kubectl timed out")?
            .context("cannot run kubectl")?;
        if !output.status.success() {
            bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// An object as JSON.
    async fn get_object(&self, object: &ObjectRef) -> Result<String> {
        let list = object.resource.list_path(object.namespace.as_deref());
        self.get(&format!("{list}/{}", object.name), "application/json")
            .await
    }

    async fn get(&self, path: &str, accept: &str) -> Result<String> {
        let request = Request::get(path).header(ACCEPT, accept).body(Vec::new())?;
        with_timeout(self.client.request_text(request))
            .await?
            .map_err(describe_error)
    }
}

async fn with_timeout<T>(future: impl Future<Output = T>) -> Result<T> {
    tokio::time::timeout(REQUEST_TIMEOUT, future)
        .await
        .map_err(|_| anyhow!("request timed out after {}s", REQUEST_TIMEOUT.as_secs()))
}

/// Keeps the server's own message for API errors instead of the verbose debug output.
fn describe_error(error: kube::Error) -> anyhow::Error {
    match error {
        kube::Error::Api(status) if !status.message.is_empty() => anyhow!("{}", status.message),
        other => anyhow::Error::new(other),
    }
}
