//! How much CPU and memory is used, compared to what was asked for.

use std::{collections::HashMap, iter};

use anyhow::Result;
use serde::Deserialize;

use super::{Resource, quantity::parse_quantity, table::parse::null_to_default};

/// An amount of CPU in cores, or of memory in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meter {
    /// Unknown without a metrics server.
    pub used: Option<f64>,
    pub request: Option<f64>,
    /// The most there can be: the limit, or all that a node has.
    pub limit: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub name: String,
    pub cpu: Meter,
    pub memory: Meter,
}

/// Whether the cluster measures usage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Metrics {
    #[default]
    Ready,
    /// Not at the moment, or not yet for this object.
    Unavailable,
    /// There is no metrics server.
    Missing,
}

/// What an object uses, in total and by its containers or pods.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub total: Part,
    pub parts: Vec<Part>,
    /// Whether the limit is all that there is, as for a node.
    pub is_node: bool,
    pub metrics: Metrics,
}

impl Resource {
    /// Whether these are, or are made of, pods that use CPU and memory.
    pub fn has_usage(&self) -> bool {
        self.selects_pods()
            || self.is_containers()
            || matches!(
                self.qualified_name().as_str(),
                "pods" | "nodes" | "namespaces"
            )
    }

    /// What the metrics server calls pods or nodes.
    pub(super) fn metrics(plural: &str) -> Self {
        Self {
            group: "metrics.k8s.io".into(),
            version: "v1beta1".into(),
            plural: plural.into(),
            singular: String::new(),
            kind: String::new(),
            short_names: Vec::new(),
            namespaced: plural == "pods",
        }
    }
}

#[derive(Deserialize)]
struct List<T> {
    #[serde(
        default = "Vec::new",
        deserialize_with = "null_to_default",
        bound = "T: Deserialize<'de>"
    )]
    items: Vec<T>,
}

#[derive(Deserialize)]
pub(super) struct Metadata {
    pub(super) name: String,
    namespace: Option<String>,
    #[serde(default, rename = "ownerReferences")]
    pub(super) owners: Vec<Owner>,
}

#[derive(Deserialize)]
pub(super) struct Owner {
    pub(super) kind: String,
    pub(super) name: String,
}

#[derive(Deserialize)]
pub(super) struct Pod {
    pub(super) metadata: Metadata,
    spec: Spec,
    status: Option<Status>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    containers: Vec<Container>,
    #[serde(default)]
    init_containers: Vec<Container>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Container {
    name: String,
    restart_policy: Option<String>,
    #[serde(default)]
    resources: Resources,
}

#[derive(Default, Deserialize)]
struct Resources {
    #[serde(default)]
    requests: HashMap<String, String>,
    #[serde(default)]
    limits: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Status {
    phase: Option<String>,
    #[serde(default)]
    allocatable: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Node {
    status: Status,
}

#[derive(Deserialize)]
struct PodMetrics {
    metadata: Metadata,
    #[serde(default)]
    containers: Vec<ContainerMetrics>,
}

#[derive(Deserialize)]
struct ContainerMetrics {
    name: String,
    usage: HashMap<String, String>,
}

#[derive(Deserialize)]
struct NodeMetrics {
    usage: HashMap<String, String>,
}

/// An amount of CPU in cores, or of memory in bytes, that is used, out of all that a node has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Amount {
    pub(super) used: f64,
    pub(super) of: Option<f64>,
}

/// What pods or nodes use of CPU and memory, by namespace and name.
pub(super) type UsageByName = HashMap<(Option<String>, String), [Amount; 2]>;

/// Reads a list of the metrics of pods or nodes.
pub(super) fn parse_usage(json: &str) -> Result<UsageByName> {
    #[derive(Deserialize)]
    struct Item {
        metadata: Metadata,
        #[serde(default)]
        containers: Vec<ContainerMetrics>,
        /// Only nodes have this.
        #[serde(default)]
        usage: HashMap<String, String>,
    }
    let List { items } = serde_json::from_str::<List<Item>>(json)?;
    let usage = items.into_iter().map(|item| {
        let sum = |resource: &str| {
            let parts = item.containers.iter().map(|container| &container.usage);
            parts
                .chain([&item.usage])
                .filter_map(|used| amount(used, resource))
                .sum()
        };
        let used = ["cpu", "memory"].map(|resource| Amount {
            used: sum(resource),
            of: None,
        });
        ((item.metadata.namespace, item.metadata.name), used)
    });
    Ok(usage.collect())
}

/// Puts what `usage` uses out of all that each node in a list of `nodes` has.
pub(super) fn add_allocatable(usage: &mut UsageByName, nodes: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Item {
        metadata: Metadata,
        status: Status,
    }
    let List { items } = serde_json::from_str::<List<Item>>(nodes)?;
    for item in items {
        if let Some(amounts) = usage.get_mut(&(None, item.metadata.name)) {
            for (amount, resource) in amounts.iter_mut().zip(["cpu", "memory"]) {
                amount.of = self::amount(&item.status.allocatable, resource);
            }
        }
    }
    Ok(())
}

/// Whether a metrics server is among the API groups, given a list of those.
pub(super) fn has_metrics_server(groups: &str) -> Result<bool> {
    #[derive(Deserialize)]
    struct Groups {
        groups: Vec<Group>,
    }
    #[derive(Deserialize)]
    struct Group {
        name: String,
    }
    let Groups { groups } = serde_json::from_str(groups)?;
    Ok(groups.iter().any(|group| group.name == "metrics.k8s.io"))
}

/// Reads a list of pods.
pub(super) fn parse_pods(json: &str) -> Result<Vec<Pod>> {
    Ok(serde_json::from_str::<List<Pod>>(json)?.items)
}

/// Reads a single pod.
pub(super) fn parse_pod(json: &str) -> Result<Vec<Pod>> {
    Ok(vec![serde_json::from_str(json)?])
}

/// What pods use, by container if there is just one of them. `metrics` is a list of their metrics,
/// if there are any.
pub(super) fn pod_usage(pods: &[Pod], metrics: Option<&str>) -> Result<Usage> {
    let metrics = match metrics {
        Some(json) => serde_json::from_str::<List<PodMetrics>>(json)?.items,
        None => Vec::new(),
    };
    let used: HashMap<_, _> = metrics
        .iter()
        .flat_map(|pod| {
            let Metadata {
                name, namespace, ..
            } = &pod.metadata;
            pod.containers
                .iter()
                .map(move |container| ((namespace, name, &container.name), &container.usage))
        })
        .collect();
    let by_pod: Vec<_> = pods
        .iter()
        .filter(|pod| pod.is_alive())
        .map(|pod| {
            let Metadata {
                name, namespace, ..
            } = &pod.metadata;
            let parts: Vec<_> = pod
                .running_containers()
                .map(|container| {
                    container.part(used.get(&(namespace, name, &container.name)).copied())
                })
                .collect();
            (name, parts)
        })
        .collect();
    let parts = match &by_pod[..] {
        [(_, containers)] => containers.clone(),
        pods => pods
            .iter()
            .map(|(name, containers)| sum((*name).clone(), containers))
            .collect(),
    };
    Ok(Usage {
        total: sum(String::new(), &parts),
        parts,
        is_node: false,
        metrics: Metrics::Ready,
    })
}

/// What a node uses, and what its pods may.
pub(super) fn node_usage(node: &str, pods: &[Pod], metrics: Option<&str>) -> Result<Usage> {
    let Node { status } = serde_json::from_str(node)?;
    let metrics: Option<NodeMetrics> = metrics.map(serde_json::from_str).transpose()?;
    let asked = pod_usage(pods, None)?.total;
    let meter = |resource: &str, asked: Meter| Meter {
        used: metrics
            .as_ref()
            .and_then(|metrics| amount(&metrics.usage, resource)),
        request: asked.request,
        limit: amount(&status.allocatable, resource),
    };
    Ok(Usage {
        total: Part {
            name: String::new(),
            cpu: meter("cpu", asked.cpu),
            memory: meter("memory", asked.memory),
        },
        parts: Vec::new(),
        is_node: true,
        metrics: Metrics::Ready,
    })
}

impl Pod {
    /// Whether it holds on to what it asked for.
    fn is_alive(&self) -> bool {
        let phase = self
            .status
            .as_ref()
            .and_then(|status| status.phase.as_deref());
        !matches!(phase, Some("Succeeded" | "Failed"))
    }

    /// The containers that run for as long as the pod does.
    fn running_containers(&self) -> impl Iterator<Item = &Container> {
        let sidecars = self
            .spec
            .init_containers
            .iter()
            .filter(|container| container.restart_policy.as_deref() == Some("Always"));
        sidecars.chain(&self.spec.containers)
    }
}

impl Container {
    fn part(&self, used: Option<&HashMap<String, String>>) -> Part {
        let meter = |resource| Meter {
            used: used.and_then(|used| amount(used, resource)),
            request: amount(&self.resources.requests, resource),
            limit: amount(&self.resources.limits, resource),
        };
        Part {
            name: self.name.clone(),
            cpu: meter("cpu"),
            memory: meter("memory"),
        }
    }
}

fn amount(amounts: &HashMap<String, String>, resource: &str) -> Option<f64> {
    parse_quantity(amounts.get(resource)?)
}

fn sum(name: String, parts: &[Part]) -> Part {
    let known = |amounts: &mut dyn Iterator<Item = Option<f64>>| {
        amounts.flatten().fold(None, |sum: Option<f64>, amount| {
            Some(sum.unwrap_or_default() + amount)
        })
    };
    let meter = |meter: fn(&Part) -> Meter| {
        let meters = || parts.iter().map(meter);
        Meter {
            used: known(&mut meters().map(|meter| meter.used)),
            request: known(&mut meters().map(|meter| meter.request)),
            // There is no limit to the sum if one of them has none.
            limit: meters()
                .map(|meter| meter.limit)
                .chain(iter::once(Some(0.)))
                .sum::<Option<f64>>()
                .filter(|_| !parts.is_empty()),
        }
    };
    Part {
        name,
        cpu: meter(|part| part.cpu),
        memory: meter(|part| part.memory),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PODS: &str = r#"{"items":[
        {"metadata":{"name":"a","namespace":"x"},"status":{"phase":"Running"},"spec":{
            "initContainers":[{"name":"setup","resources":{"requests":{"cpu":"9"}}},
                {"name":"proxy","restartPolicy":"Always","resources":{"requests":{"cpu":"50m"}}}],
            "containers":[{"name":"web","resources":{"requests":{"cpu":"100m","memory":"64Mi"},"limits":{"memory":"128Mi"}}}]}},
        {"metadata":{"name":"b","namespace":"x"},"spec":{
            "containers":[{"name":"web","resources":{"limits":{"cpu":"1","memory":"128Mi"}}}]}},
        {"metadata":{"name":"c","namespace":"x"},"status":{"phase":"Succeeded"},"spec":{
            "containers":[{"name":"web","resources":{"requests":{"cpu":"5"}}}]}}]}"#;

    #[test]
    fn adds_up_pods() {
        let metrics = r#"{"items":[{"metadata":{"name":"a","namespace":"x"},"containers":[
            {"name":"web","usage":{"cpu":"2000000n","memory":"1Mi"}},
            {"name":"proxy","usage":{"cpu":"1m","memory":"1Mi"}}]}]}"#;
        let usage = pod_usage(&parse_pods(PODS).unwrap(), Some(metrics)).unwrap();
        let names: Vec<_> = usage.parts.iter().map(|part| part.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        let Part { cpu, memory, .. } = usage.total;
        assert!((cpu.used.unwrap() - 0.003).abs() < 1e-9);
        assert!((cpu.request.unwrap() - 0.15).abs() < 1e-9);
        // Not every container has one.
        assert_eq!(cpu.limit, None);
        assert_eq!(memory.used, Some(2_097_152.));
        assert_eq!(usage.parts[1].memory.limit, Some(134_217_728.));
        assert_eq!(usage.parts[1].cpu.used, None);
    }

    #[test]
    fn splits_a_pod_into_containers() {
        let pods = parse_pods(PODS).unwrap();
        let usage = pod_usage(&pods[..1], None).unwrap();
        let names: Vec<_> = usage.parts.iter().map(|part| part.name.as_str()).collect();
        assert_eq!(names, ["proxy", "web"]);
        assert_eq!(usage.total.cpu.used, None);
        assert_eq!(pod_usage(&[], None).unwrap().total, Part::default());
    }

    #[test]
    fn detects_metrics_servers() {
        let groups = r#"{"groups":[{"name":"apps"},{"name":"custom.metrics.k8s.io"}]}"#;
        assert!(!has_metrics_server(groups).unwrap());
        assert!(has_metrics_server(r#"{"groups":[{"name":"metrics.k8s.io"}]}"#).unwrap());
    }

    #[test]
    fn adds_what_nodes_have() {
        let metrics =
            r#"{"items":[{"metadata":{"name":"a"},"usage":{"cpu":"500m","memory":"1Gi"}}]}"#;
        let nodes = r#"{"items":[{"metadata":{"name":"a"},"status":{"allocatable":{"cpu":"4"}}},
            {"metadata":{"name":"b"},"status":{"allocatable":{"cpu":"2"}}}]}"#;
        let mut usage = parse_usage(metrics).unwrap();
        add_allocatable(&mut usage, nodes).unwrap();
        let [cpu, memory] = usage[&(None, "a".to_string())];
        assert_eq!((cpu.used, cpu.of), (0.5, Some(4.)));
        assert_eq!((memory.used, memory.of), (1_073_741_824., None));
        assert_eq!(usage.len(), 1);
    }

    #[test]
    fn compares_nodes_to_all_they_have() {
        let node = r#"{"status":{"allocatable":{"cpu":"4","memory":"1Gi"}}}"#;
        let metrics = r#"{"usage":{"cpu":"500m","memory":"256Mi"}}"#;
        let usage = node_usage(node, &parse_pods(PODS).unwrap(), Some(metrics)).unwrap();
        assert_eq!(usage.total.cpu.used, Some(0.5));
        assert_eq!(usage.total.cpu.limit, Some(4.));
        assert_eq!(usage.total.memory.request, Some(67_108_864.));
    }
}
