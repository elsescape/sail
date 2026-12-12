use super::Resource;

/// A common resource shown in the explorer.
pub struct CatalogEntry {
    pub section: &'static str,
    pub label: &'static str,
    /// The shortcut that opens the resource in GPUI key binding syntax, if it has one.
    pub keys: &'static str,
    /// What to type after `:` to open it, as in k9s.
    pub alias: &'static str,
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
    ($($section:literal { $($keys:literal $alias:literal $label:literal $gv:literal $plural:literal $kind:literal $short:literal $namespaced:literal;)* })*) => {
        &[$($(CatalogEntry {
            section: $section,
            label: $label,
            keys: $keys,
            alias: $alias,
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
        "alt-1" "po" "Pods" "v1" "pods" "Pod" "po" true;
        "alt-2" "dp" "Deployments" "apps/v1" "deployments" "Deployment" "deploy" true;
        "alt-3" "sts" "StatefulSets" "apps/v1" "statefulsets" "StatefulSet" "sts" true;
        "alt-4" "ds" "DaemonSets" "apps/v1" "daemonsets" "DaemonSet" "ds" true;
        "alt-5" "job" "Jobs" "batch/v1" "jobs" "Job" "" true;
        "alt-6" "cj" "CronJobs" "batch/v1" "cronjobs" "CronJob" "cj" true;
        "" "rs" "ReplicaSets" "apps/v1" "replicasets" "ReplicaSet" "rs" true;
        "" "hpa" "Autoscalers" "autoscaling/v2" "horizontalpodautoscalers" "HorizontalPodAutoscaler" "hpa" true;
    }
    "Helm" {
        "" "helm" "Releases" "helm.sh/v3" "releases" "Release" "helm" true;
    }
    "Argo CD" {
        "" "app" "Applications" "argoproj.io/v1alpha1" "applications" "Application" "app" true;
        "" "appset" "ApplicationSets" "argoproj.io/v1alpha1" "applicationsets" "ApplicationSet" "appset" true;
    }
    "Network" {
        "alt-7" "svc" "Services" "v1" "services" "Service" "svc" true;
        "alt-8" "ing" "Ingresses" "networking.k8s.io/v1" "ingresses" "Ingress" "ing" true;
        "" "eps" "EndpointSlices" "discovery.k8s.io/v1" "endpointslices" "EndpointSlice" "" true;
    }
    "Config" {
        "alt-9" "cm" "ConfigMaps" "v1" "configmaps" "ConfigMap" "cm" true;
        "" "sec" "Secrets" "v1" "secrets" "Secret" "" true;
        "" "sa" "ServiceAccounts" "v1" "serviceaccounts" "ServiceAccount" "sa" true;
    }
    "Storage" {
        "" "pvc" "Volume Claims" "v1" "persistentvolumeclaims" "PersistentVolumeClaim" "pvc" true;
        "" "pv" "Volumes" "v1" "persistentvolumes" "PersistentVolume" "pv" false;
    }
    "Cluster" {
        "" "ns" "Namespaces" "v1" "namespaces" "Namespace" "ns" false;
        "" "no" "Nodes" "v1" "nodes" "Node" "no" false;
        "" "ev" "Events" "v1" "events" "Event" "ev" true;
    }
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_aliases_are_unique() {
        let mut keys: Vec<_> = CATALOG.iter().map(|entry| entry.alias).collect();
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }
}
