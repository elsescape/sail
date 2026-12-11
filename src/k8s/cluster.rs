use std::{collections::BTreeMap, future::Future, process::Stdio, time::Duration};

use anyhow::{Context as _, Result, anyhow, bail};
use http::{Request, header::ACCEPT};
use kube::{
    Client, Config,
    config::{KubeConfigOptions, Kubeconfig},
};
use serde::Deserialize;
use tokio::process::Command;

use super::{Resource, Table, parse_discovery};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const KUBECTL_TIMEOUT: Duration = Duration::from_secs(60);
const LOG_LINES: usize = 500;

const TABLE: &str = "application/json;as=Table;v=v1;g=meta.k8s.io,application/json";
const DISCOVERY: &str = "application/json;g=apidiscovery.k8s.io;v=v2;as=APIGroupDiscoveryList,\
     application/json;g=apidiscovery.k8s.io;v=v2beta1;as=APIGroupDiscoveryList";

/// A context from the user's kubeconfig.
#[derive(Clone, Debug)]
pub struct ContextEntry {
    pub name: String,
    pub cluster: String,
    pub current: bool,
}

/// Reads the available contexts, with the current one first.
pub fn load_contexts() -> Result<Vec<ContextEntry>> {
    let config = Kubeconfig::read().context("cannot read kubeconfig")?;
    let current = config.current_context.unwrap_or_default();
    let mut contexts: Vec<_> = config
        .contexts
        .into_iter()
        .map(|context| ContextEntry {
            current: context.name == current,
            cluster: context.context.map(|c| c.cluster).unwrap_or_default(),
            name: context.name,
        })
        .collect();
    contexts.sort_by(|a, b| b.current.cmp(&a.current).then_with(|| a.name.cmp(&b.name)));
    Ok(contexts)
}

/// Which objects of a resource to list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListQuery {
    /// `None` lists every namespace.
    pub namespace: Option<String>,
    pub label_selector: Option<String>,
    pub field_selector: Option<String>,
}

impl ListQuery {
    fn path(&self, resource: &Resource) -> String {
        let mut path = resource.list_path(self.namespace.as_deref());
        let selectors = [
            ("labelSelector", &self.label_selector),
            ("fieldSelector", &self.field_selector),
        ];
        let mut separator = '?';
        for (key, value) in selectors {
            if let Some(value) = value {
                path.push(separator);
                path.push_str(key);
                path.push('=');
                path.push_str(&percent_encode(value));
                separator = '&';
            }
        }
        path
    }
}

/// Identifies one object for `kubectl`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectRef {
    pub resource: Resource,
    pub namespace: Option<String>,
    pub name: String,
}

impl ObjectRef {
    fn slash_name(&self) -> String {
        format!("{}/{}", self.resource.qualified_name(), self.name)
    }
}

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
        let path = format!(
            "{}/{}",
            object.resource.list_path(object.namespace.as_deref()),
            object.name
        );
        let json = self.get(&path, "application/json").await?;
        parse_pod_selector(&json)?
            .with_context(|| format!("{} does not select any pods", object.name))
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
        self.kubectl(
            object,
            &["logs", "--all-containers", &tail],
            &[&object.slash_name()],
        )
        .await
    }

    async fn kubectl(&self, object: &ObjectRef, flags: &[&str], args: &[&str]) -> Result<String> {
        let mut command = Command::new("kubectl");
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

fn parse_pod_selector(json: &str) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct Object {
        spec: Spec,
    }
    #[derive(Deserialize)]
    struct Spec {
        selector: Option<Selector>,
    }
    // Services hold a plain label map; workloads hold a structured selector.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Selector {
        Structured(Structured),
        Labels(BTreeMap<String, String>),
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Structured {
        #[serde(default)]
        match_labels: BTreeMap<String, String>,
        #[serde(default)]
        match_expressions: Vec<Expression>,
    }
    #[derive(Deserialize)]
    struct Expression {
        key: String,
        operator: String,
        #[serde(default)]
        values: Vec<String>,
    }

    let equals = |labels: BTreeMap<String, String>| {
        labels
            .into_iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
    };
    let terms = match serde_json::from_str::<Object>(json)?.spec.selector {
        None => Vec::new(),
        Some(Selector::Labels(labels)) => equals(labels),
        Some(Selector::Structured(selector)) => {
            let mut terms = equals(selector.match_labels);
            for Expression {
                key,
                operator,
                values,
            } in selector.match_expressions
            {
                let values = values.join(",");
                terms.push(match operator.as_str() {
                    "In" => format!("{key} in ({values})"),
                    "NotIn" => format!("{key} notin ({values})"),
                    "Exists" => key,
                    "DoesNotExist" => format!("!{key}"),
                    other => bail!("unknown selector operator {other}"),
                });
            }
            terms
        }
    };
    Ok((!terms.is_empty()).then(|| terms.join(",")))
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_path_encodes_selectors() {
        let pods = crate::k8s::CATALOG[0].resource();
        let query = ListQuery {
            namespace: Some("web".into()),
            label_selector: Some("app=api,tier in (a,b)".into()),
            field_selector: Some("spec.nodeName=n1".into()),
        };
        assert_eq!(
            query.path(&pods),
            "/api/v1/namespaces/web/pods?labelSelector=app%3Dapi%2Ctier%20in%20%28a%2Cb%29\
             &fieldSelector=spec.nodeName%3Dn1"
        );
    }

    #[test]
    fn selectors_of_workloads_and_services() {
        let deployment = r#"{"spec":{"selector":{"matchLabels":{"app":"a"},
            "matchExpressions":[{"key":"env","operator":"In","values":["x","y"]},
                                {"key":"old","operator":"DoesNotExist"}]}}}"#;
        assert_eq!(
            parse_pod_selector(deployment).unwrap().as_deref(),
            Some("app=a,env in (x,y),!old")
        );
        let service = r#"{"spec":{"selector":{"app":"a","tier":"b"}}}"#;
        assert_eq!(
            parse_pod_selector(service).unwrap().as_deref(),
            Some("app=a,tier=b")
        );
        assert_eq!(parse_pod_selector(r#"{"spec":{}}"#).unwrap(), None);
    }
}
