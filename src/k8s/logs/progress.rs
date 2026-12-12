//! Whether there is more to come from a program.

use anyhow::Result;
use k8s_openapi::api::{
    batch::v1::Job,
    core::v1::{ContainerStatus, Pod},
};

use crate::k8s::ObjectRef;

/// Whether `object`, which may be one container of a pod, has ended for good.
pub(super) fn has_ended(object: &ObjectRef, json: &str) -> Result<bool> {
    Ok(match object.resource.qualified_name().as_str() {
        "pods" => pod_has_ended(&serde_json::from_str(json)?, object.container.as_deref()),
        "jobs.batch" => {
            let job: Job = serde_json::from_str(json)?;
            let conditions = job.status.and_then(|status| status.conditions);
            conditions.into_iter().flatten().any(|condition| {
                matches!(condition.type_.as_str(), "Complete" | "Failed")
                    && condition.status == "True"
            })
        }
        _ => false,
    })
}

fn pod_has_ended(pod: &Pod, container: Option<&str>) -> bool {
    let phase = pod.status.as_ref().and_then(|it| it.phase.as_deref());
    if matches!(phase, Some("Succeeded" | "Failed")) {
        return true;
    }
    let Some(status) = statuses(pod).find(|it| Some(it.name.as_str()) == container) else {
        return false;
    };
    let state = status.state.as_ref();
    let Some(terminated) = state.and_then(|state| state.terminated.as_ref()) else {
        return false;
    };
    let spec = pod.spec.as_ref();
    let inits = spec.and_then(|spec| spec.init_containers.as_ref());
    let is_sidecar = |policy: &Option<String>| policy.as_deref() == Some("Always");
    let is_init = inits
        .into_iter()
        .flatten()
        .any(|init| init.name == status.name && !is_sidecar(&init.restart_policy));
    let policy = spec.and_then(|spec| spec.restart_policy.as_deref());
    let succeeded = terminated.exit_code == 0;
    policy == Some("Never") || succeeded && (is_init || policy == Some("OnFailure"))
}

/// What tells apart the runs of each container of a pod, if it has several.
pub(super) fn runs(json: &str) -> Result<Vec<(String, String)>> {
    let pod: Pod = serde_json::from_str(json)?;
    Ok(statuses(&pod)
        .filter_map(|status| Some((status.name.clone(), status.container_id.clone()?)))
        .collect())
}

/// What tells apart the runs of each container of a list of pods.
pub(super) fn runs_of_pods(json: &str) -> Result<Vec<(String, String)>> {
    let pods: k8s_openapi::List<Pod> = serde_json::from_str(json)?;
    let runs = pods.items.iter().flat_map(|pod| {
        let name = pod.metadata.name.as_deref().unwrap_or_default();
        statuses(pod).filter_map(move |status| {
            let id = status.container_id.clone()?;
            Some((format!("{name}/{}", status.name), id))
        })
    });
    Ok(runs.collect())
}

/// How many containers a list of pods has, of every kind, as `kubectl logs --all-containers`
/// follows them all.
pub(super) fn containers_of_pods(json: &str) -> Result<usize> {
    let pods: k8s_openapi::List<Pod> = serde_json::from_str(json)?;
    let count = pods
        .items
        .iter()
        .filter_map(|pod| pod.spec.as_ref())
        .map(|spec| {
            let inits = spec.init_containers.as_ref().map_or(0, Vec::len);
            let ephemeral = spec.ephemeral_containers.as_ref().map_or(0, Vec::len);
            spec.containers.len() + inits + ephemeral
        });
    Ok(count.sum())
}

/// Whether a container runs now that did not before.
pub(super) fn has_new_run(before: &[(String, String)], now: &[(String, String)]) -> bool {
    now.iter().any(|run| !before.contains(run))
}

fn statuses(pod: &Pod) -> impl Iterator<Item = &ContainerStatus> {
    let status = pod.status.as_ref();
    let inits = status.and_then(|it| it.init_container_statuses.as_ref());
    let main = status.and_then(|it| it.container_statuses.as_ref());
    inits.into_iter().chain(main).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    fn pod(container: Option<&str>) -> ObjectRef {
        ObjectRef {
            resource: CATALOG[0].resource(),
            namespace: Some("web".into()),
            name: "api".into(),
            container: container.map(Into::into),
        }
    }

    #[test]
    fn knows_what_will_not_go_on() {
        let json = |phase: &str, policy: &str, code: i32| {
            format!(
                r#"{{"spec":{{"restartPolicy":"{policy}","containers":[],
                    "initContainers":[{{"name":"setup"}}]}},
                    "status":{{"phase":"{phase}",
                    "initContainerStatuses":[{{"name":"setup","ready":true,"restartCount":0,
                        "image":"","imageID":"","state":{{"terminated":{{"exitCode":0}}}}}}],
                    "containerStatuses":[{{"name":"main","ready":false,"restartCount":0,
                        "image":"","imageID":"","containerID":"docker://{code}",
                        "state":{{"terminated":{{"exitCode":{code}}}}}}}]}}}}"#
            )
        };
        let ended = |container, json: &str| has_ended(&pod(container), json).unwrap();
        assert!(ended(None, &json("Succeeded", "Never", 0)));
        let crashing = json("Running", "Always", 1);
        assert!(!ended(None, &crashing));
        assert!(!ended(Some("main"), &crashing));
        assert!(ended(Some("setup"), &crashing));
        assert!(ended(Some("main"), &json("Running", "Never", 1)));
        assert!(ended(Some("main"), &json("Running", "OnFailure", 0)));
        assert!(!ended(Some("main"), &json("Running", "OnFailure", 1)));

        let pods = r#"{"items":[{"spec":{"containers":[{"name":"a"},{"name":"b"}],
            "initContainers":[{"name":"setup"}]}},{"spec":{"containers":[{"name":"a"}]}}]}"#;
        assert_eq!(containers_of_pods(pods).unwrap(), 4);

        let before = runs(&crashing).unwrap();
        assert!(!has_new_run(&before, &before));
        assert!(!has_new_run(&before, &[]));
        assert!(has_new_run(&before, &runs(&json("", "", 2)).unwrap()));
    }
}
