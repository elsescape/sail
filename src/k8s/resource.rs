use serde::Deserialize;

/// A listable Kubernetes resource type, built in or discovered from the cluster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub group: String,
    pub version: String,
    pub plural: String,
    pub singular: String,
    pub kind: String,
    pub short_names: Vec<String>,
    pub namespaced: bool,
}

impl Resource {
    /// The API path that lists this resource, in `namespace` or across all namespaces.
    pub fn list_path(&self, namespace: Option<&str>) -> String {
        let root = if self.group.is_empty() {
            format!("/api/{}", self.version)
        } else {
            format!("/apis/{}/{}", self.group, self.version)
        };
        match namespace.filter(|_| self.namespaced) {
            Some(namespace) => format!("{root}/namespaces/{namespace}/{}", self.plural),
            None => format!("{root}/{}", self.plural),
        }
    }

    /// The unambiguous name `kubectl` accepts, such as `pods` or `deployments.apps`.
    pub fn qualified_name(&self) -> String {
        if self.group.is_empty() {
            self.plural.clone()
        } else {
            format!("{}.{}", self.plural, self.group)
        }
    }

    /// Whether `name` is an exact name or alias of this resource.
    pub fn is_named(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.plural == name
            || self.singular == name
            || self.qualified_name() == name
            || self.short_names.contains(&name)
    }

    /// Whether pods can be listed through this resource's selector.
    pub fn selects_pods(&self) -> bool {
        matches!(
            self.qualified_name().as_str(),
            "deployments.apps"
                | "statefulsets.apps"
                | "daemonsets.apps"
                | "replicasets.apps"
                | "jobs.batch"
                | "services"
        )
    }

    /// Whether `kubectl logs` can resolve this resource to pods.
    pub fn has_logs(&self) -> bool {
        self.plural == "pods" && self.group.is_empty()
            || self.selects_pods() && self.plural != "services"
    }
}

/// A common resource shown in the explorer.
pub struct CatalogEntry {
    pub section: &'static str,
    pub label: &'static str,
    /// Keystrokes that open the resource, in GPUI key binding syntax.
    pub keys: &'static str,
    group: &'static str,
    version: &'static str,
    plural: &'static str,
    kind: &'static str,
    short_name: &'static str,
    namespaced: bool,
}

impl CatalogEntry {
    pub fn resource(&self) -> Resource {
        Resource {
            group: self.group.into(),
            version: self.version.into(),
            plural: self.plural.into(),
            singular: self.kind.to_lowercase(),
            kind: self.kind.into(),
            short_names: (!self.short_name.is_empty())
                .then(|| self.short_name.to_string())
                .into_iter()
                .collect(),
            namespaced: self.namespaced,
        }
    }
}

macro_rules! catalog {
    ($($section:literal { $($keys:literal $label:literal $gv:literal $plural:literal $kind:literal $short:literal $namespaced:literal;)* })*) => {
        &[$($(CatalogEntry {
            section: $section,
            label: $label,
            keys: $keys,
            group: split_group_version($gv).0,
            version: split_group_version($gv).1,
            plural: $plural,
            kind: $kind,
            short_name: $short,
            namespaced: $namespaced,
        },)*)*]
    };
}

const fn split_group_version(group_version: &str) -> (&str, &str) {
    let bytes = group_version.as_bytes();
    let mut ix = 0;
    while ix < bytes.len() {
        if bytes[ix] == b'/' {
            let (group, version) = group_version.split_at(ix);
            return (group, version.split_at(1).1);
        }
        ix += 1;
    }
    ("", group_version)
}

pub static CATALOG: &[CatalogEntry] = catalog! {
    "Workloads" {
        "1" "Pods" "v1" "pods" "Pod" "po" true;
        "2" "Deployments" "apps/v1" "deployments" "Deployment" "deploy" true;
        "3" "StatefulSets" "apps/v1" "statefulsets" "StatefulSet" "sts" true;
        "4" "DaemonSets" "apps/v1" "daemonsets" "DaemonSet" "ds" true;
        "5" "Jobs" "batch/v1" "jobs" "Job" "" true;
        "6" "CronJobs" "batch/v1" "cronjobs" "CronJob" "cj" true;
        "g r" "ReplicaSets" "apps/v1" "replicasets" "ReplicaSet" "rs" true;
        "g h" "Autoscalers" "autoscaling/v2" "horizontalpodautoscalers" "HorizontalPodAutoscaler" "hpa" true;
    }
    "Network" {
        "7" "Services" "v1" "services" "Service" "svc" true;
        "8" "Ingresses" "networking.k8s.io/v1" "ingresses" "Ingress" "ing" true;
        "g p" "EndpointSlices" "discovery.k8s.io/v1" "endpointslices" "EndpointSlice" "" true;
    }
    "Config" {
        "9" "ConfigMaps" "v1" "configmaps" "ConfigMap" "cm" true;
        "g s" "Secrets" "v1" "secrets" "Secret" "" true;
        "g a" "ServiceAccounts" "v1" "serviceaccounts" "ServiceAccount" "sa" true;
    }
    "Storage" {
        "g v" "Volume Claims" "v1" "persistentvolumeclaims" "PersistentVolumeClaim" "pvc" true;
        "g w" "Volumes" "v1" "persistentvolumes" "PersistentVolume" "pv" false;
    }
    "Cluster" {
        "g n" "Namespaces" "v1" "namespaces" "Namespace" "ns" false;
        "g o" "Nodes" "v1" "nodes" "Node" "no" false;
        "g e" "Events" "v1" "events" "Event" "ev" true;
    }
};

#[derive(Deserialize)]
struct GroupList {
    #[serde(default)]
    items: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    #[serde(default)]
    metadata: GroupMetadata,
    #[serde(default)]
    versions: Vec<Version>,
}

#[derive(Default, Deserialize)]
struct GroupMetadata {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Version {
    version: String,
    #[serde(default)]
    resources: Vec<DiscoveredResource>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscoveredResource {
    resource: String,
    #[serde(default)]
    response_kind: ResponseKind,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    singular_resource: String,
    #[serde(default)]
    verbs: Vec<String>,
    #[serde(default)]
    short_names: Vec<String>,
}

#[derive(Default, Deserialize)]
struct ResponseKind {
    #[serde(default)]
    kind: String,
}

/// Parses an aggregated discovery document into its listable resources.
///
/// Versions come in the server's order of preference, so the first one serving a resource wins.
pub fn parse_discovery(json: &str) -> serde_json::Result<Vec<Resource>> {
    let groups: GroupList = serde_json::from_str(json)?;
    let mut resources: Vec<Resource> = Vec::new();
    for group in groups.items {
        let first_in_group = resources.len();
        for version in group.versions {
            for found in version.resources {
                let listable = found.verbs.iter().any(|verb| verb == "list");
                let known = resources[first_in_group..]
                    .iter()
                    .any(|resource| resource.plural == found.resource);
                if !listable || known {
                    continue;
                }
                resources.push(Resource {
                    group: group.metadata.name.clone(),
                    version: version.version.clone(),
                    singular: if found.singular_resource.is_empty() {
                        found.response_kind.kind.to_lowercase()
                    } else {
                        found.singular_resource
                    },
                    plural: found.resource,
                    kind: found.response_kind.kind,
                    short_names: found.short_names,
                    namespaced: found.scope == "Namespaced",
                });
            }
        }
    }
    Ok(resources)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog(plural: &str) -> Resource {
        CATALOG
            .iter()
            .map(CatalogEntry::resource)
            .find(|resource| resource.plural == plural)
            .unwrap()
    }

    #[test]
    fn list_paths() {
        assert_eq!(catalog("pods").list_path(None), "/api/v1/pods");
        assert_eq!(
            catalog("deployments").list_path(Some("web")),
            "/apis/apps/v1/namespaces/web/deployments"
        );
        assert_eq!(catalog("nodes").list_path(Some("web")), "/api/v1/nodes");
    }

    #[test]
    fn names_and_aliases() {
        let deployments = catalog("deployments");
        for name in ["deploy", "Deployment", "deployments", "deployments.apps"] {
            assert!(deployments.is_named(name), "{name}");
        }
        assert!(!deployments.is_named("dep"));
    }

    #[test]
    fn catalog_keys_are_unique() {
        let mut keys: Vec<_> = CATALOG.iter().map(|entry| entry.keys).collect();
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }

    #[test]
    fn discovery_keeps_preferred_listable_resources() {
        let json = r#"{"items":[{"metadata":{"name":"example.com"},"versions":[
            {"version":"v2","resources":[
                {"resource":"widgets","responseKind":{"kind":"Widget"},"scope":"Namespaced",
                 "singularResource":"widget","verbs":["get","list"],"shortNames":["wd"]},
                {"resource":"reviews","responseKind":{"kind":"Review"},"scope":"Cluster","verbs":["create"]}]},
            {"version":"v1","resources":[
                {"resource":"widgets","responseKind":{"kind":"Widget"},"scope":"Namespaced","verbs":["list"]},
                {"resource":"gears","responseKind":{"kind":"Gear"},"scope":"Cluster","verbs":["list"]}]}
        ]}]}"#;
        let resources = parse_discovery(json).unwrap();
        let summary: Vec<_> = resources
            .iter()
            .map(|r| (r.plural.as_str(), r.version.as_str(), r.namespaced))
            .collect();
        assert_eq!(summary, [("widgets", "v2", true), ("gears", "v1", false)]);
        assert!(resources[0].is_named("wd"));
        assert_eq!(resources[1].singular, "gear");
    }
}
