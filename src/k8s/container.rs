//! The containers of a pod, listed as if they were objects of their own.

use anyhow::Result;
use k8s_openapi::{
    api::core::v1::{ContainerPort, ContainerState, ContainerStatus, Pod},
    jiff::Timestamp,
};

use super::{
    Resource, Table,
    table::{Column, Row},
};

const COLUMNS: [&str; 8] = [
    "NAME", "KIND", "READY", "STATUS", "RESTARTS", "AGE", "PORTS", "IMAGE",
];

impl Resource {
    /// What containers are to Sail. The API server does not know them.
    pub fn containers() -> Self {
        Self {
            group: String::new(),
            version: "v1".into(),
            plural: "containers".into(),
            singular: "container".into(),
            kind: "Container".into(),
            short_names: Vec::new(),
            namespaced: true,
        }
    }

    pub fn is_containers(&self) -> bool {
        self.qualified_name() == "containers"
    }
}

/// One of the kinds of container in a pod, as far as they are alike.
struct Container {
    name: String,
    kind: &'static str,
    image: String,
    ports: Vec<ContainerPort>,
}

/// Lists the containers of a pod, given the pod's JSON.
pub fn container_table(json: &str, now: Timestamp) -> Result<Table> {
    let pod: Pod = serde_json::from_str(json)?;
    let status = pod.status.unwrap_or_default();
    let statuses: Vec<_> = [
        status.init_container_statuses,
        status.container_statuses,
        status.ephemeral_container_statuses,
    ]
    .into_iter()
    .flatten()
    .flatten()
    .collect();
    let rows = containers(pod.spec.unwrap_or_default())
        .into_iter()
        .map(|container| {
            let status = statuses.iter().find(|status| status.name == container.name);
            row(container, status, pod.metadata.namespace.clone(), now)
        })
        .collect();
    let columns = COLUMNS
        .map(|name| Column {
            name: name.into(),
            wide: false,
        })
        .into();
    Ok(Table { columns, rows })
}

fn containers(spec: k8s_openapi::api::core::v1::PodSpec) -> Vec<Container> {
    let init = spec.init_containers.into_iter().flatten().map(|container| {
        // Those that keep running are beside the others, rather than before them.
        let sidecar = container.restart_policy.as_deref() == Some("Always");
        (if sidecar { "sidecar" } else { "init" }, container)
    });
    let main = spec
        .containers
        .into_iter()
        .map(|container| ("main", container));
    let ephemeral = spec
        .ephemeral_containers
        .into_iter()
        .flatten()
        .map(|container| Container {
            name: container.name,
            kind: "ephemeral",
            image: container.image.unwrap_or_default(),
            ports: Vec::new(),
        });
    init.chain(main)
        .map(|(kind, container)| Container {
            name: container.name,
            kind,
            image: container.image.unwrap_or_default(),
            ports: container.ports.unwrap_or_default(),
        })
        .chain(ephemeral)
        .collect()
}

fn row(
    container: Container,
    status: Option<&ContainerStatus>,
    namespace: Option<String>,
    now: Timestamp,
) -> Row {
    let ready = status.is_some_and(|status| status.ready);
    let ports: Vec<_> = container.ports.iter().map(port_text).collect();
    Row {
        cells: vec![
            container.name.clone(),
            container.kind.into(),
            if ready { "1/1" } else { "0/1" }.into(),
            status
                .and_then(|status| status.state.as_ref())
                .map_or_else(|| "Pending".into(), state_text),
            status.map_or(0, |status| status.restart_count).to_string(),
            status
                .and_then(|status| started_at(status.state.as_ref()?))
                .map_or_else(
                    String::new,
                    |start| age(now.as_second() - start.as_second()),
                ),
            ports.join(","),
            container.image,
        ],
        name: container.name,
        namespace,
    }
}

/// The state in the words of `kubectl get pods`.
fn state_text(state: &ContainerState) -> String {
    if let Some(waiting) = &state.waiting {
        waiting.reason.clone().unwrap_or_else(|| "Waiting".into())
    } else if let Some(terminated) = &state.terminated {
        match &terminated.reason {
            Some(reason) => reason.clone(),
            None if terminated.exit_code == 0 => "Completed".into(),
            None => "Error".into(),
        }
    } else if state.running.is_some() {
        "Running".into()
    } else {
        "Pending".into()
    }
}

fn started_at(state: &ContainerState) -> Option<Timestamp> {
    let running = state.running.as_ref().and_then(|it| it.started_at.as_ref());
    let ended = state
        .terminated
        .as_ref()
        .and_then(|it| it.started_at.as_ref());
    Some(running.or(ended)?.0)
}

fn port_text(port: &ContainerPort) -> String {
    let protocol = port.protocol.as_deref().unwrap_or("TCP");
    let number = port.container_port;
    match &port.name {
        Some(name) => format!("{name}:{number}/{protocol}"),
        None => format!("{number}/{protocol}"),
    }
}

/// Formats seconds as the API server does, more or less.
fn age(seconds: i64) -> String {
    const MINUTE: i64 = 60;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    let two = |value: i64, unit: char, rest: i64, small: char| match rest {
        0 => format!("{value}{unit}"),
        rest => format!("{value}{unit}{rest}{small}"),
    };
    match seconds.max(0) {
        s if s < 2 * MINUTE => format!("{s}s"),
        s if s < 10 * MINUTE => two(s / MINUTE, 'm', s % MINUTE, 's'),
        s if s < 3 * HOUR => format!("{}m", s / MINUTE),
        s if s < 8 * HOUR => two(s / HOUR, 'h', s % HOUR / MINUTE, 'm'),
        s if s < 2 * DAY => format!("{}h", s / HOUR),
        s if s < 8 * DAY => two(s / DAY, 'd', s % DAY / HOUR, 'h'),
        s => format!("{}d", s / DAY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_every_kind_of_container() {
        let json = r#"{"metadata":{"name":"web","namespace":"prod"},
            "spec":{
                "initContainers":[{"name":"setup","image":"busybox"},
                    {"name":"proxy","image":"envoy","restartPolicy":"Always"}],
                "containers":[{"name":"nginx","image":"nginx:1",
                    "ports":[{"name":"http","containerPort":80,"protocol":"TCP"},{"containerPort":53,"protocol":"UDP"}]},
                    {"name":"new","image":"a"}]},
            "status":{
                "initContainerStatuses":[{"name":"setup","ready":true,"restartCount":0,"image":"","imageID":"",
                    "state":{"terminated":{"exitCode":0,"reason":"Completed","startedAt":"2026-01-01T00:00:00Z"}}}],
                "containerStatuses":[{"name":"nginx","ready":false,"restartCount":3,"image":"","imageID":"",
                    "state":{"waiting":{"reason":"CrashLoopBackOff"}}}]}}"#;
        let now = "2026-01-01T00:05:30Z".parse().unwrap();
        let table = container_table(json, now).unwrap();
        let rows: Vec<_> = table.rows.iter().map(|row| row.cells.join("|")).collect();
        assert_eq!(
            rows,
            [
                "setup|init|1/1|Completed|0|5m30s||busybox",
                "proxy|sidecar|0/1|Pending|0|||envoy",
                "nginx|main|0/1|CrashLoopBackOff|3||http:80/TCP,53/UDP|nginx:1",
                "new|main|0/1|Pending|0|||a",
            ]
        );
        assert_eq!(table.rows[0].namespace.as_deref(), Some("prod"));
        // A pod that has not been scheduled yet.
        let pending = container_table(r#"{"spec":{"containers":[{"name":"a"}]}}"#, now).unwrap();
        assert_eq!(pending.rows.len(), 1);
    }

    #[test]
    fn formats_ages() {
        for (seconds, text) in [
            (-5, "0s"),
            (90, "90s"),
            (300, "5m"),
            (330, "5m30s"),
            (3 * 3600 + 120, "3h2m"),
            (30 * 3600, "30h"),
            (100 * 86400, "100d"),
        ] {
            assert_eq!(age(seconds), text);
        }
    }
}
