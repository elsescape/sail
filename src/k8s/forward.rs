//! Forwarding local ports to pods, through `kubectl`.

use std::{
    io::ErrorKind,
    net::{Ipv4Addr, Ipv6Addr, TcpListener},
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use anyhow::{Context as _, Result, bail};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::{Child, Command},
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    task::JoinHandle,
};

use super::{ObjectRef, Resource, kubectl::kubectl, runtime::RUNTIME};

/// How long to wait before connecting again, as when a pod is replaced by another.
const RETRY_DELAY: Duration = Duration::from_secs(2);
/// How often to try before giving up.
const MAX_RETRIES: usize = 15;
/// Programs need to be privileged to listen on ports below this.
const FIRST_FREE_PORT: u16 = 1024;

impl Resource {
    /// Whether these are, or lead to, pods with ports.
    pub fn can_forward(&self) -> bool {
        self.qualified_name() == "pods" || self.is_containers() || self.selects_pods()
    }
}

/// A port that an object says it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub number: u16,
    pub name: Option<String>,
}

/// What to connect: a port of this computer to one of an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortPair {
    pub local: u16,
    pub remote: u16,
}

impl PortPair {
    /// Finds a free local port, preferably like `remote`.
    pub fn suggest(remote: u16) -> Self {
        let first = if remote < FIRST_FREE_PORT {
            8000 + remote
        } else {
            remote
        };
        let local = (first..=first.saturating_add(100)).find(|&port| is_free(port));
        Self {
            local: local.unwrap_or(first),
            remote,
        }
    }

    /// Reads pairs such as `8080:80`, or just the remote port, separated by spaces or commas.
    pub fn parse_all(text: &str) -> Result<Vec<Self>> {
        let pairs = text
            .split([' ', ','])
            .filter(|pair| !pair.is_empty())
            .map(Self::parse)
            .collect::<Result<Vec<_>>>()?;
        if pairs.is_empty() {
            bail!("Type a port, or a pair such as 8080:80");
        }
        Ok(pairs)
    }

    fn parse(text: &str) -> Result<Self> {
        let port = |text: &str| {
            text.parse()
                .ok()
                .filter(|port| *port != 0)
                .with_context(|| format!("“{text}” is not a port"))
        };
        match text.split_once(':') {
            Some((local, remote)) => Ok(Self {
                local: port(local)?,
                remote: port(remote)?,
            }),
            None => Ok(Self::suggest(port(text)?)),
        }
    }
}

/// Whether nothing on this computer listens on `port`.
fn is_free(port: u16) -> bool {
    // Not every computer has IPv6.
    let is_taken = |result: std::io::Result<TcpListener>| {
        result.is_err_and(|error| error.kind() == ErrorKind::AddrInUse)
    };
    !is_taken(TcpListener::bind((Ipv4Addr::LOCALHOST, port)))
        && !is_taken(TcpListener::bind((Ipv6Addr::LOCALHOST, port)))
}

/// The TCP ports of an object, or only those of one of its containers.
pub(super) fn parse_ports(json: &str, container: Option<&str>) -> Result<Vec<Port>> {
    let object: Value = serde_json::from_str(json)?;
    let spec = &object["spec"];
    // Workloads describe the pods they make.
    let pod = spec.pointer("/template/spec").unwrap_or(spec);
    let items = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let containers = ["containers", "initContainers"]
        .into_iter()
        .flat_map(|kind| items(&pod[kind]))
        .filter(|it| container.is_none_or(|name| it["name"] == name));
    let mut ports = Vec::new();
    let declared = containers.flat_map(|container| items(&container["ports"]));
    for port in items(&spec["ports"]).into_iter().chain(declared) {
        if port["protocol"].as_str().is_some_and(|name| name != "TCP") {
            continue;
        }
        let number = port["port"].as_u64().or(port["containerPort"].as_u64());
        let Some(number) = number.and_then(|number| u16::try_from(number).ok()) else {
            continue;
        };
        let port = Port {
            number,
            name: port["name"].as_str().map(Into::into),
        };
        if !ports.contains(&port) {
            ports.push(port);
        }
    }
    Ok(ports)
}

/// How a forwarded port is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardStatus {
    Starting,
    Ready,
    /// It worked before, so it may again.
    Reconnecting,
    Failed(String),
}

/// A port that is forwarded until this is dropped.
pub struct Forward {
    /// Shared so that it can be ended at once, even when the app is about to quit.
    child: SharedChild,
    work: JoinHandle<()>,
}

type SharedChild = Arc<Mutex<Option<Child>>>;

impl Forward {
    pub(super) fn start(
        context: &str,
        object: &ObjectRef,
        ports: PortPair,
    ) -> (Self, UnboundedReceiver<ForwardStatus>) {
        let args = kubectl_args(context, object, ports);
        let (report, statuses) = unbounded_channel();
        let child = SharedChild::default();
        let shared = child.clone();
        let work = RUNTIME.spawn(async move { run(&args, &shared, &report).await });
        (Self { child, work }, statuses)
    }
}

impl Drop for Forward {
    fn drop(&mut self) {
        self.work.abort();
        if let Some(child) = lock(&self.child).as_mut() {
            // It may have ended by itself.
            child.start_kill().ok();
        }
    }
}

fn lock(child: &SharedChild) -> std::sync::MutexGuard<'_, Option<Child>> {
    child.lock().unwrap_or_else(PoisonError::into_inner)
}

fn kubectl_args(context: &str, object: &ObjectRef, ports: PortPair) -> Vec<String> {
    let mut args = vec!["port-forward".into(), format!("--context={context}")];
    if let Some(namespace) = &object.namespace {
        args.push(format!("--namespace={namespace}"));
    }
    // Only for this computer, and not on IPv6 alone if something else has the port.
    args.push("--address=127.0.0.1".into());
    args.push("--".into());
    args.push(object.slash_name());
    args.push(format!("{}:{}", ports.local, ports.remote));
    args
}

/// Forwards until it fails, or fails too often after it worked.
async fn run(args: &[String], child: &SharedChild, report: &UnboundedSender<ForwardStatus>) {
    let mut has_worked = false;
    let mut retries = 0;
    loop {
        let (worked, error) = match forward_once(args, child, report).await {
            Ok(ended) => ended,
            Err(error) => (false, format!("{error:#}")),
        };
        // Which kubectl says in a roundabout way.
        let error = if error.starts_with("unable to listen on") {
            "the local port is already in use".into()
        } else {
            error
        };
        if worked {
            has_worked = true;
            retries = 0;
        }
        if !has_worked || retries == MAX_RETRIES {
            report.send(ForwardStatus::Failed(error)).ok();
            return;
        }
        retries += 1;
        report.send(ForwardStatus::Reconnecting).ok();
        tokio::time::sleep(RETRY_DELAY).await;
    }
}

/// Runs `kubectl` until it ends. Returns whether it ever worked, and what it said last.
async fn forward_once(
    args: &[String],
    shared: &SharedChild,
    report: &UnboundedSender<ForwardStatus>,
) -> Result<(bool, String)> {
    let mut child = Command::new(kubectl())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("cannot run kubectl")?;
    let output = child.stdout.take().context("kubectl has no output")?;
    let errors = child.stderr.take().context("kubectl has no errors")?;
    *lock(shared) = Some(child);

    let mut worked = false;
    let mut error = String::new();
    tokio::join!(
        for_each_line(output, |line| {
            if line.starts_with("Forwarding from") {
                worked = true;
                report.send(ForwardStatus::Ready).ok();
            }
        }),
        for_each_line(errors, |line| error = line),
    );
    // Dropping it also makes sure that it has ended.
    lock(shared).take();
    if error.is_empty() {
        error = "kubectl ended".into();
    }
    Ok((worked, error.trim_start_matches("error: ").into()))
}

async fn for_each_line(stream: impl AsyncRead + Unpin, mut read: impl FnMut(String)) {
    let mut lines = BufReader::new(stream).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if !line.trim().is_empty() {
            read(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    #[test]
    fn reads_port_pairs() {
        let pair = |local, remote| PortPair { local, remote };
        assert_eq!(
            PortPair::parse_all("8080:80, 9000:90").unwrap(),
            [pair(8080, 80), pair(9000, 90)]
        );
        for text in ["", "x", "0:80", "80:70000", "1:2:3", "80:"] {
            assert!(PortPair::parse_all(text).is_err(), "{text}");
        }
    }

    #[test]
    fn suggests_free_ports() {
        let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(!is_free(port));
        assert_ne!(PortPair::suggest(port).local, port);
        assert!(PortPair::suggest(80).local >= 8080);
        // There are no ports after the last one.
        assert_eq!(PortPair::suggest(u16::MAX).remote, u16::MAX);
    }

    #[test]
    fn finds_ports() {
        let numbers = |json, container| -> Vec<u16> {
            let ports = parse_ports(json, container).unwrap();
            ports.into_iter().map(|port| port.number).collect()
        };
        let service =
            r#"{"spec":{"ports":[{"port":80,"targetPort":"http"},{"port":53,"protocol":"UDP"}]}}"#;
        assert_eq!(numbers(service, None), [80]);
        let pod = r#"{"spec":{"containers":[
            {"name":"web","ports":[{"containerPort":8080,"name":"http","protocol":"TCP"}]},
            {"name":"log"},
            {"name":"stats","ports":[{"containerPort":9100}]}]}}"#;
        assert_eq!(numbers(pod, None), [8080, 9100]);
        assert_eq!(numbers(pod, Some("stats")), [9100]);
        let deployment = r#"{"spec":{"template":{"spec":{"containers":[
            {"name":"web","ports":[{"containerPort":80}]}]}}}}"#;
        assert_eq!(numbers(deployment, None), [80]);
        assert!(numbers(r#"{"spec":{}}"#, None).is_empty());
    }

    #[test]
    fn forwards_only_for_this_computer() {
        let object = ObjectRef {
            resource: CATALOG[0].resource(),
            namespace: Some("web".into()),
            name: "api".into(),
            container: Some("main".into()),
        };
        let ports = PortPair {
            local: 8080,
            remote: 80,
        };
        assert_eq!(
            kubectl_args("dev", &object, ports).join(" "),
            "port-forward --context=dev --namespace=web --address=127.0.0.1 -- pods/api 8080:80"
        );
    }
}
