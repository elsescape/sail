use std::time::{Duration, SystemTime};

use super::{ObjectRef, Resource};

/// How long the name of a cron job may be in that of a job, which may have 63 characters.
const MAX_NAME: usize = 46;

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
    /// Keeps new pods off a node.
    Cordon,
    Uncordon,
    /// Moves all pods to other nodes.
    Drain,
    /// Runs a cron job now.
    Trigger,
    /// Stops a cron job from running, or lets it run again.
    Suspend(bool),
    /// Goes back to this revision of a Helm release, or to the one before if 0.
    Rollback(u32),
    /// Has Argo CD apply what Git has for an application.
    Sync,
    /// Has Argo CD compare an application with Git again; hard also forgets cached manifests.
    Refresh {
        hard: bool,
    },
}

impl Change {
    /// The `kubectl` command that makes this change, without the object unless that is a flag.
    pub(super) fn kubectl_args(self, object: &ObjectRef) -> Vec<String> {
        let args: &[&str] = match self {
            Self::Delete => &["delete", "--wait=false"],
            Self::Kill => &["delete", "--wait=false", "--grace-period=0", "--force"],
            Self::Restart => &["rollout", "restart"],
            Self::Scale(replicas) => {
                return vec!["scale".into(), format!("--replicas={replicas}")];
            }
            Self::Cordon => &["cordon"],
            Self::Uncordon => &["uncordon"],
            Self::Drain => &[
                "drain",
                "--ignore-daemonsets",
                "--delete-emptydir-data",
                "--timeout=5m",
            ],
            Self::Trigger => {
                let name: String = object.name.chars().take(MAX_NAME).collect();
                let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
                let now = now.unwrap_or_default().as_secs();
                return vec![
                    "create".into(),
                    "job".into(),
                    format!("{name}-manual-{now:x}"),
                    format!("--from=cronjob/{}", object.name),
                ];
            }
            // Not run with `kubectl`, but this is what it would be.
            Self::Rollback(revision) => {
                let mut args = vec!["rollout".into(), "undo".into()];
                if revision > 0 {
                    args.push(format!("--to-revision={revision}"));
                }
                return args;
            }
            Self::Sync => {
                // What the Argo CD CLI asks for, with the revision that the application names.
                let patch = r#"{"operation":{"initiatedBy":{"username":"sail"},"sync":{"syncStrategy":{"hook":{}}}}}"#;
                return vec![
                    "patch".into(),
                    "--type=merge".into(),
                    format!("--patch={patch}"),
                ];
            }
            Self::Refresh { hard } => {
                let level = if hard { "hard" } else { "normal" };
                let patch = format!(
                    r#"{{"metadata":{{"annotations":{{"argocd.argoproj.io/refresh":"{level}"}}}}}}"#
                );
                return vec![
                    "patch".into(),
                    "--type=merge".into(),
                    format!("--patch={patch}"),
                ];
            }
            Self::Suspend(suspend) => {
                let patch = format!(r#"{{"spec":{{"suspend":{suspend}}}}}"#);
                return vec![
                    "patch".into(),
                    "--type=merge".into(),
                    format!("--patch={patch}"),
                ];
            }
        };
        args.iter().map(ToString::to_string).collect()
    }
}

impl Change {
    /// Whether the object comes after the command.
    pub(super) fn names_object(self) -> bool {
        self != Self::Trigger
    }

    pub(super) fn timeout(self) -> Duration {
        Duration::from_secs(if self == Self::Drain { 6 * 60 } else { 60 })
    }
}

impl Resource {
    pub fn can_change(&self, change: Change) -> bool {
        let name = self.qualified_name();
        if self.is_releases() {
            return matches!(change, Change::Delete | Change::Rollback(_));
        }
        if self.is_revisions() {
            return matches!(change, Change::Rollback(_));
        }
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
            Change::Cordon | Change::Uncordon | Change::Drain => name == "nodes",
            Change::Trigger | Change::Suspend(_) => name == "cronjobs.batch",
            Change::Rollback(_) => false,
            Change::Sync | Change::Refresh { .. } => name == "applications.argoproj.io",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    #[test]
    fn kubectl_commands() {
        let object = ObjectRef {
            resource: CATALOG[0].resource(),
            namespace: Some("web".into()),
            name: "x".repeat(52),
            container: None,
        };
        let command = |change: Change| change.kubectl_args(&object).join(" ");
        let trigger = Change::Trigger.kubectl_args(&object);
        assert!(trigger[2].len() <= 63, "{}", trigger[2]);
        assert_eq!(
            command(Change::Suspend(true)),
            r#"patch --type=merge --patch={"spec":{"suspend":true}}"#
        );
        assert_eq!(command(Change::Delete), "delete --wait=false");
        assert_eq!(
            command(Change::Kill),
            "delete --wait=false --grace-period=0 --force"
        );
        assert_eq!(command(Change::Restart), "rollout restart");
        assert_eq!(command(Change::Scale(0)), "scale --replicas=0");
        assert_eq!(
            command(Change::Refresh { hard: true }),
            r#"patch --type=merge --patch={"metadata":{"annotations":{"argocd.argoproj.io/refresh":"hard"}}}"#
        );
        assert!(command(Change::Sync).contains(r#"{"operation":{"#));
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
