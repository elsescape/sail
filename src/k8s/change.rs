use super::Resource;

/// A change to one object. These and an [`Edit`](super::Edit) are the only ways
/// Sail writes to a cluster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Delete,
    /// Deletes a pod without giving it time to shut down.
    Kill,
    /// Replaces all pods of a workload, a few at a time.
    Restart,
    /// Runs this many pods.
    Scale(u32),
}

impl Change {
    /// The `kubectl` command that makes this change, without the object.
    pub(super) fn kubectl_args(self) -> Vec<String> {
        let args: &[&str] = match self {
            Self::Delete => &["delete", "--wait=false"],
            Self::Kill => &["delete", "--wait=false", "--grace-period=0", "--force"],
            Self::Restart => &["rollout", "restart"],
            Self::Scale(replicas) => {
                return vec!["scale".into(), format!("--replicas={replicas}")];
            }
        };
        args.iter().map(ToString::to_string).collect()
    }
}

impl Resource {
    pub fn can_change(&self, change: Change) -> bool {
        let name = self.qualified_name();
        match change {
            // A container only goes with its pod.
            Change::Delete => !self.is_containers(),
            Change::Kill => name == "pods",
            Change::Restart => matches!(
                name.as_str(),
                "deployments.apps" | "statefulsets.apps" | "daemonsets.apps"
            ),
            Change::Scale(_) => matches!(
                name.as_str(),
                "deployments.apps" | "statefulsets.apps" | "replicasets.apps"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    #[test]
    fn kubectl_commands() {
        let command = |change: Change| change.kubectl_args().join(" ");
        assert_eq!(command(Change::Delete), "delete --wait=false");
        assert_eq!(
            command(Change::Kill),
            "delete --wait=false --grace-period=0 --force"
        );
        assert_eq!(command(Change::Restart), "rollout restart");
        assert_eq!(command(Change::Scale(0)), "scale --replicas=0");
    }

    #[test]
    fn only_workloads_restart_and_only_pods_are_killed() {
        let able = |change| -> Vec<_> {
            let resources = CATALOG.iter().map(|entry| entry.resource());
            let able = resources.filter(|resource| resource.can_change(change));
            able.map(|resource| resource.plural).collect()
        };
        assert_eq!(able(Change::Kill), ["pods"]);
        assert_eq!(
            able(Change::Restart),
            ["deployments", "statefulsets", "daemonsets"]
        );
        assert_eq!(
            able(Change::Scale(0)),
            ["deployments", "statefulsets", "replicasets"]
        );
    }
}
