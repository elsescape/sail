use super::Resource;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_keys_are_unique() {
        let mut keys: Vec<_> = CATALOG.iter().map(|entry| entry.keys).collect();
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }
}
