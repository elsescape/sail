mod catalog;
mod discovery;

use serde::{Deserialize, Serialize};

pub use catalog::{CATALOG, CatalogEntry};
pub use discovery::parse_discovery;

/// A listable Kubernetes resource type, built in or discovered from the cluster.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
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

    /// What to call one of these, such as `pod`.
    pub fn singular_name(&self) -> &str {
        if self.singular.is_empty() {
            &self.plural
        } else {
            &self.singular
        }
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

    pub fn is_secret(&self) -> bool {
        self.plural == "secrets" && self.group.is_empty()
    }

    /// Whether `kubectl logs` can resolve this resource to pods.
    pub fn has_logs(&self) -> bool {
        self.plural == "pods" && self.group.is_empty()
            || self.is_containers()
            || self.selects_pods() && self.plural != "services"
    }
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
}
