use std::{future::Future, process::Stdio, time::Duration};

use anyhow::{Context as _, Result, anyhow, bail};
use futures::{AsyncBufReadExt, Stream};
use http::{
    Request,
    header::{ACCEPT, ACCEPT_ENCODING, CONTENT_TYPE},
};
use k8s_openapi::jiff::Timestamp;
use kube::{Client, Config, config::KubeConfigOptions};
use tokio::{process::Command, sync::mpsc::UnboundedReceiver};

use super::{
    CATALOG, Change, Draft, Edit, Event, Forward, ForwardStatus, ListQuery, LogOptions, LogStream,
    ObjectRef, Owner, Port, PortPair, Resource, ShellCommand, Table, TableWatch, Usage,
    container::container_table,
    event::{names_of, parse_events},
    forward::parse_ports,
    kubeconfig,
    kubectl::kubectl,
    owner::parse_owner,
    resource::parse_discovery,
    secret::decode_secret,
    selector::parse_pod_selector,
    tunnel,
    usage::{
        Metrics, Pod, UsageByName, add_allocatable, has_metrics_server, node_usage, parse_pod,
        parse_pods, parse_usage, pod_usage,
    },
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const METRICS_TIMEOUT: Duration = Duration::from_secs(3);
const KUBECTL_TIMEOUT: Duration = Duration::from_secs(60);

const TABLE: &str = "application/json;as=Table;v=v1;g=meta.k8s.io,application/json";
const DISCOVERY: &str = "application/json;g=apidiscovery.k8s.io;v=v2;as=APIGroupDiscoveryList,\
     application/json;g=apidiscovery.k8s.io;v=v2beta1;as=APIGroupDiscoveryList";

/// A connection to the cluster behind one kubeconfig context.
#[derive(Clone)]
pub struct Cluster {
    context: String,
    client: Client,
    default_namespace: String,
    /// The SSH host it was reached through, if any.
    jump_host: Option<String>,
}

impl Cluster {
    pub async fn connect(context: String) -> Result<Self> {
        let options = KubeConfigOptions {
            context: Some(context.clone()),
            ..Default::default()
        };
        let kubeconfig = kubeconfig::files().for_context(&context)?;
        let config = Config::from_custom_kubeconfig(kubeconfig, &options)
            .await
            .context("cannot load kubeconfig context")?;
        let mut config = config;
        let jump_host = tunnel::host(&context);
        if let Some(proxy) = tunnel::open(&context).await? {
            config.proxy_url = Some(proxy.parse().context("cannot use the tunnel's proxy")?);
        }
        let default_namespace = config.default_namespace.clone();
        let client = Client::try_from(config).map_err(describe_error)?;
        Ok(Self {
            context,
            client,
            default_namespace,
            jump_host,
        })
    }

    pub(super) fn context(&self) -> &str {
        &self.context
    }

    /// Whether it was reached otherwise than the user now wants it reached.
    pub fn is_reached_otherwise(&self) -> bool {
        self.jump_host != tunnel::host(&self.context)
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
        // Not of the cluster, but listed as if they were.
        if super::kubectl::has_helm() {
            resources.push(Resource::releases());
        }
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
        if resource.is_releases() {
            return self.releases(query, Timestamp::now()).await;
        }
        if resource.is_revisions() {
            return self.revisions(query, Timestamp::now()).await;
        }
        if let Some(app) = &query.app {
            return self.managed(query.namespace.as_deref(), app).await;
        }
        let path = query.path(resource);
        let is_argo = is_argo(resource);
        let status = async {
            match is_argo {
                true => Some(self.get_json(&path).await),
                false => None,
            }
        };
        let (json, usage, status) = tokio::join!(
            self.get(&path, TABLE),
            self.usage_by_name(resource, query),
            status
        );
        let status = status.transpose()?;
        let with_namespace = resource.namespaced && query.namespace.is_none();
        let mut table = Table::parse(&json?, with_namespace).context("unexpected list response")?;
        if let Some(owner) = &query.owner {
            table.rows.retain(|row| row.owners.contains(owner));
        }
        if let Some(status) = &status {
            if resource.qualified_name() == "applicationsets.argoproj.io" {
                table.add_application_counts(status)?;
            } else {
                if query.owner.is_none() {
                    table.add_application_sets();
                }
                table.add_application_errors(status)?;
            }
        }
        if let Some(usage) = usage {
            table.add_usage(&usage);
        }
        Ok(table)
    }

    /// Whether a list can be kept up to date by watching it, rather than by listing it again.
    pub fn can_watch(resource: &Resource, query: &ListQuery) -> bool {
        query.pod.is_none()
            && query.app.is_none()
            && !resource.is_releases()
            && !resource.is_revisions()
            && !is_argo(resource)
    }

    /// Lists `resource`, and then follows how it changes. Only for what [`Self::can_watch`].
    pub fn watch(&self, resource: &Resource, query: &ListQuery) -> TableWatch {
        TableWatch::start(self.clone(), resource.clone(), query.clone())
    }

    /// What all the pods or nodes of a list use, if that is known.
    pub(super) async fn usage_by_name(
        &self,
        resource: &Resource,
        query: &ListQuery,
    ) -> Option<UsageByName> {
        let name = resource.qualified_name();
        if name != "pods" && name != "nodes" {
            return None;
        }
        let query = ListQuery {
            // They have no other fields.
            field_selector: None,
            ..query.clone()
        };
        let path = query.path(&Resource::metrics(&name));
        let nodes = async {
            if name != "nodes" {
                return None;
            }
            self.get_metrics(&query.path(resource)).await
        };
        // The list itself must not have to wait for long.
        let both = async { tokio::join!(self.get_metrics(&path), nodes) };
        let (json, nodes) = tokio::time::timeout(METRICS_TIMEOUT, both).await.ok()?;
        let mut usage = parse_usage(&json?).ok()?;
        if let Some(nodes) = nodes {
            // What is used is still worth showing without all that there is.
            add_allocatable(&mut usage, &nodes).ok();
        }
        Some(usage)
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
        if object.resource.is_helm() {
            return self.describe_release(object).await;
        }
        // They have a place of their own.
        let flags = ["describe", "--show-events=false"];
        self.kubectl(object, &flags, &[&object.slash_name()]).await
    }

    /// What happened to `object`, and to the pods it is made of.
    pub async fn events(&self, object: &ObjectRef) -> Result<Vec<Event>> {
        // A release is no object of the cluster, so nothing happens to it there.
        if object.resource.is_helm() {
            return Ok(Vec::new());
        }
        let mut query = ListQuery {
            namespace: object.namespace.clone(),
            ..Default::default()
        };
        let mut names = None;
        if object.resource.qualified_name() == "namespaces" {
            query.namespace = Some(object.name.clone());
        } else if object.resource.selects_pods() {
            let pods = self.pods(object).await.unwrap_or_default();
            let own = (object.resource.kind.clone(), object.name.clone());
            names = Some(names_of(&pods).chain([own]).collect());
        } else {
            let ObjectRef { resource, name, .. } = object;
            query.field_selector = Some(format!(
                "involvedObject.kind={},involvedObject.name={name}",
                resource.kind
            ));
        }
        let path = query.path(&Resource::events());
        let json = self.get(&path, "application/json").await?;
        parse_events(&json, names.as_ref())
    }

    /// How much CPU and memory `object` uses.
    pub async fn usage(&self, object: &ObjectRef) -> Result<Usage> {
        let resource = object.resource.qualified_name();
        let (pods, metrics) = match resource.as_str() {
            "pods" => {
                let pod = object_path(object)?;
                let metrics = Resource::metrics("pods").list_path(object.namespace.as_deref());
                let metrics = format!("{metrics}/{}", object.name);
                let pods = parse_pod(&self.get(&pod, "application/json").await?)?;
                let metrics = self.get_metrics(&metrics).await;
                (pods, metrics.map(|json| format!(r#"{{"items":[{json}]}}"#)))
            }
            "nodes" => {
                let pods = self.pods(object).await?;
                let metrics = Resource::metrics("nodes").list_path(None);
                let metrics = self
                    .get_metrics(&format!("{metrics}/{}", object.name))
                    .await;
                let node = self.get_object(object).await?;
                let usage = node_usage(&node, &pods, metrics.as_deref())?;
                return Ok(self.with_metrics(usage, metrics.is_some()).await);
            }
            _ => {
                let query = self.pod_query(object).await?;
                let metrics = query.path(&Resource::metrics("pods"));
                let pods = query.path(&CATALOG[0].resource());
                let pods = parse_pods(&self.get(&pods, "application/json").await?)?;
                (pods, self.get_metrics(&metrics).await)
            }
        };
        let usage = pod_usage(&pods, metrics.as_deref())?;
        Ok(self.with_metrics(usage, metrics.is_some()).await)
    }

    /// The pods that `object` is made of.
    async fn pods(&self, object: &ObjectRef) -> Result<Vec<Pod>> {
        let path = self.pod_query(object).await?.path(&CATALOG[0].resource());
        parse_pods(&self.get(&path, "application/json").await?)
    }

    /// Finds the pods that `object` is made of, unless it is a pod.
    async fn pod_query(&self, object: &ObjectRef) -> Result<ListQuery> {
        let mut query = ListQuery {
            namespace: object.namespace.clone(),
            ..Default::default()
        };
        match object.resource.qualified_name().as_str() {
            "nodes" => query.field_selector = Some(format!("spec.nodeName={}", object.name)),
            "namespaces" => query.namespace = Some(object.name.clone()),
            _ => query.label_selector = Some(self.pod_selector(object).await?),
        }
        Ok(query)
    }

    /// Adds why nothing was measured, if so.
    async fn with_metrics(&self, usage: Usage, is_measured: bool) -> Usage {
        if is_measured {
            return usage;
        }
        let groups = self.get("/apis", "application/json").await;
        let metrics = match groups.and_then(|groups| has_metrics_server(&groups)) {
            Ok(false) => Metrics::Missing,
            _ => Metrics::Unavailable,
        };
        Usage { metrics, ..usage }
    }

    /// What a metrics server says, if there is one that knows.
    async fn get_metrics(&self, path: &str) -> Option<String> {
        self.get(path, "application/json").await.ok()
    }

    /// What `object` belongs to.
    pub async fn owner(&self, object: &ObjectRef) -> Result<Option<Owner>> {
        parse_owner(&self.get_object(object).await?)
    }

    pub async fn yaml(&self, object: &ObjectRef) -> Result<String> {
        if object.resource.is_helm() {
            return self.release_values(object).await;
        }
        self.kubectl(object, &["get", "--output=yaml"], &[&object.slash_name()])
            .await
    }

    /// Starts to read the logs of `object`.
    pub fn logs(&self, object: &ObjectRef, options: LogOptions) -> LogStream {
        LogStream::start(self.clone(), object.clone(), options)
    }

    /// Changes `object`, and returns what `kubectl` says about it.
    pub async fn change(&self, object: &ObjectRef, change: Change) -> Result<String> {
        // Without a namespace, kubectl would silently pick one.
        object_path(object)?;
        if object.resource.is_helm() {
            return self.change_release(object, change).await;
        }
        let flags = change.kubectl_args(object);
        let flags: Vec<_> = flags.iter().map(String::as_str).collect();
        let name = object.slash_name();
        let names = if change.names_object() {
            &[name.as_str()][..]
        } else {
            &[]
        };
        self.kubectl_within(change.timeout(), object, &flags, names)
            .await
    }

    /// Starts to edit `object`.
    pub async fn draft(&self, object: &ObjectRef) -> Result<Draft> {
        Draft::new(object.clone(), &self.get_object(object).await?)
    }

    /// Makes the changes in `edit`.
    pub async fn save(&self, edit: &Edit) -> Result<()> {
        let body = edit.body(&self.get_object(edit.object()).await?)?;
        // Strict, so that a misspelled field is an error rather than ignored.
        let path = object_path(edit.object())? + "?fieldValidation=Strict&fieldManager=sail";
        let request = Request::patch(path)
            .header(CONTENT_TYPE, "application/merge-patch+json")
            .body(body)?;
        with_timeout(self.client.request_text(request))
            .await?
            .map_err(describe_error)?;
        Ok(())
    }

    /// What to run for a shell in a pod: bash if it has that, or else sh.
    pub fn shell(&self, object: &ObjectRef) -> ShellCommand {
        ShellCommand::new(&self.context, object)
    }

    /// What to run to connect to what a pod is running already.
    pub fn attach(&self, object: &ObjectRef) -> ShellCommand {
        ShellCommand::attach(&self.context, object)
    }

    /// The ports that `object` says it has.
    pub async fn ports(&self, object: &ObjectRef) -> Result<Vec<Port>> {
        parse_ports(&self.get_object(object).await?, object.container.as_deref())
    }

    /// Forwards a local port to `object`, and tells how that goes.
    pub fn forward(
        &self,
        object: &ObjectRef,
        ports: PortPair,
    ) -> (Forward, UnboundedReceiver<ForwardStatus>) {
        Forward::start(&self.context, object, ports)
    }

    async fn kubectl(&self, object: &ObjectRef, flags: &[&str], args: &[&str]) -> Result<String> {
        self.kubectl_within(KUBECTL_TIMEOUT, object, flags, args)
            .await
    }

    async fn kubectl_within(
        &self,
        timeout: Duration,
        object: &ObjectRef,
        flags: &[&str],
        args: &[&str],
    ) -> Result<String> {
        let mut command = Command::new(kubectl());
        command
            .env("KUBECONFIG", kubeconfig::files().variable(&self.context))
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
        let output = tokio::time::timeout(timeout, command.output())
            .await
            .context("kubectl timed out")?
            .context("cannot run kubectl")?;
        if !output.status.success() {
            bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// An object as JSON.
    /// The pods in `namespace` that have `labels`, as JSON.
    pub(super) async fn pods_with_labels(
        &self,
        namespace: Option<&str>,
        labels: &str,
    ) -> Result<String> {
        let query = ListQuery {
            namespace: namespace.map(str::to_string),
            label_selector: Some(labels.to_string()),
            ..Default::default()
        };
        self.get(&query.path(&CATALOG[0].resource()), "application/json")
            .await
    }

    pub(super) async fn get_table(&self, path: &str) -> Result<String> {
        self.get(path, TABLE).await
    }

    /// The lines of a watch of tables, as they come.
    pub(super) async fn watch_lines(
        &self,
        path: &str,
    ) -> Result<impl Stream<Item = std::io::Result<String>> + Send + Unpin + use<>> {
        let request = Request::get(path)
            .header(ACCEPT, TABLE)
            // Newer servers compress each event apart, which the client cannot read.
            .header(ACCEPT_ENCODING, "identity")
            .body(Vec::new())?;
        let body = with_timeout(self.client.request_stream(request))
            .await?
            .map_err(describe_error)?;
        Ok(body.lines())
    }

    pub(super) async fn get_json(&self, path: &str) -> Result<String> {
        self.get(path, "application/json").await
    }

    pub(super) async fn get_object(&self, object: &ObjectRef) -> Result<String> {
        self.get(&object_path(object)?, "application/json").await
    }

    async fn get(&self, path: &str, accept: &str) -> Result<String> {
        let request = Request::get(path).header(ACCEPT, accept).body(Vec::new())?;
        with_timeout(self.client.request_text(request))
            .await?
            .map_err(describe_error)
    }
}

/// Argo CD keeps in the status what tables leave out, so its lists are read whole.
fn is_argo(resource: &Resource) -> bool {
    matches!(
        resource.qualified_name().as_str(),
        "applications.argoproj.io" | "applicationsets.argoproj.io"
    )
}

/// The API path of an object.
fn object_path(object: &ObjectRef) -> Result<String> {
    if object.resource.namespaced && object.namespace.is_none() {
        bail!("the namespace of {} is unknown", object.name);
    }
    let list = object.resource.list_path(object.namespace.as_deref());
    Ok(format!("{list}/{}", object.name))
}

async fn with_timeout<T>(future: impl Future<Output = T>) -> Result<T> {
    tokio::time::timeout(REQUEST_TIMEOUT, future)
        .await
        .map_err(|_| anyhow!("request timed out after {}s", REQUEST_TIMEOUT.as_secs()))
}

/// Keeps the server's own message for API errors instead of the verbose debug output.
fn describe_error(error: kube::Error) -> anyhow::Error {
    match error {
        kube::Error::Api(status) if !status.message.is_empty() => {
            anyhow!("{}", readable_message(&status.message))
        }
        other => anyhow::Error::new(other),
    }
}

/// Leaves out the object that the server quotes in full before saying what is wrong with it.
fn readable_message(message: &str) -> &str {
    message
        .rfind("strict decoding error: ")
        .map_or(message, |start| &message[start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_messages() {
        let message = r#""" is invalid: patch: Invalid value: "{}": strict decoding error: unknown field "spec.a""#;
        assert_eq!(
            readable_message(message),
            r#"strict decoding error: unknown field "spec.a""#
        );
        assert_eq!(readable_message("not found"), "not found");
    }
}
