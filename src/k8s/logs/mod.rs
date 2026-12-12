//! Reading logs as they are written, through `kubectl`.

mod plain;
mod progress;
mod seen;
mod stream;

pub use stream::{LogEvent, LogStream};

use k8s_openapi::jiff::Timestamp;

use super::ObjectRef;

/// How far the logs go back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogRange {
    /// The last lines.
    #[default]
    Tail,
    /// The first lines.
    Head,
    /// Those of the last minutes.
    Minutes(u32),
}

impl LogRange {
    /// The ranges, at the positions of the keys that k9s has for them.
    pub const ALL: [Self; 7] = [
        Self::Tail,
        Self::Head,
        Self::Minutes(1),
        Self::Minutes(5),
        Self::Minutes(15),
        Self::Minutes(30),
        Self::Minutes(60),
    ];

    pub fn label(self) -> String {
        match self {
            Self::Tail => "tail".into(),
            Self::Head => "head".into(),
            Self::Minutes(60) => "1h".into(),
            Self::Minutes(minutes) => format!("{minutes}m"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LogOptions {
    pub range: LogRange,
    /// Whether to show those of the containers that ran before a restart.
    pub previous: bool,
    pub timestamps: bool,
}

impl LogOptions {
    /// Whether more may follow.
    pub fn follows(self) -> bool {
        self.range != LogRange::Head && !self.previous
    }

    /// The flags for `kubectl`, which go on from `since` if that is given.
    fn kubectl_args(self, since: Option<Timestamp>) -> Vec<String> {
        let mut args = match self.range {
            _ if since.is_some() => Vec::new(),
            LogRange::Tail => vec!["--tail=500".into()],
            LogRange::Head => vec!["--tail=-1".into(), "--limit-bytes=200000".into()],
            LogRange::Minutes(minutes) => vec![format!("--since={minutes}m"), "--tail=5000".into()],
        };
        if self.previous {
            // Not every container of a pod has restarted.
            args.extend(["--previous".into(), "--ignore-errors".into()]);
        }
        if self.follows() {
            args.push("--follow".into());
        }
        if let Some(since) = since {
            // Fractions of seconds are ignored.
            let since = Timestamp::from_second(since.as_second()).unwrap_or(since);
            args.extend([format!("--since-time={since}"), "--tail=-1".into()]);
        }
        // Those that follow have to tell where to go on from.
        if self.timestamps || self.follows() {
            args.push("--timestamps".into());
        }
        args
    }
}

/// How many containers `kubectl` follows at once, unless there are more.
const MIN_STREAMS: usize = 50;

/// The arguments of `kubectl logs` for `object`, or for all its pods if they have `labels`.
/// `streams` is how many containers there are to follow, as far as known.
fn kubectl_args(
    context: &str,
    object: &ObjectRef,
    labels: Option<&str>,
    streams: usize,
    options: LogOptions,
    since: Option<Timestamp>,
) -> Vec<String> {
    let mut args = vec!["logs".into(), format!("--context={context}")];
    if let Some(namespace) = &object.namespace {
        args.push(format!("--namespace={namespace}"));
    }
    match object.container_flag() {
        Some(container) => args.push(container),
        // By default it refuses to follow many.
        None => args.extend([
            "--all-containers".into(),
            format!("--max-log-requests={}", streams.max(MIN_STREAMS)),
        ]),
    }
    if let Some(labels) = labels {
        // Each line says which pod and container wrote it.
        args.extend([format!("--selector={labels}"), "--prefix".into()]);
    }
    args.extend(options.kubectl_args(since));
    if labels.is_none() {
        args.push("--".into());
        args.push(object.slash_name());
    }
    args
}

/// Whether the logs of `object` are those of all of its pods.
fn is_of_pods(object: &ObjectRef) -> bool {
    object.resource.selects_pods() && object.container.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    #[test]
    fn kubectl_arguments() {
        let options = LogOptions::default();
        assert_eq!(
            options.kubectl_args(None).join(" "),
            "--tail=500 --follow --timestamps"
        );
        let since = "2026-01-01T00:00:01.5Z".parse().ok();
        assert_eq!(
            options.kubectl_args(since).join(" "),
            "--follow --since-time=2026-01-01T00:00:01Z --tail=-1 --timestamps"
        );
        let options = LogOptions {
            range: LogRange::ALL[3],
            previous: true,
            timestamps: true,
        };
        assert_eq!(
            options.kubectl_args(None).join(" "),
            "--since=5m --tail=5000 --previous --ignore-errors --timestamps"
        );
        let object = ObjectRef {
            resource: CATALOG[0].resource(),
            namespace: Some("web".into()),
            name: "api".into(),
            container: None,
        };
        assert_eq!(
            kubectl_args("dev", &object, None, 0, LogOptions::default(), None).join(" "),
            "logs --context=dev --namespace=web --all-containers --max-log-requests=50 \
             --tail=500 --follow --timestamps -- pods/api"
        );
        assert_eq!(
            kubectl_args(
                "dev",
                &object,
                Some("app=web"),
                80,
                LogOptions::default(),
                None
            )
            .join(" "),
            "logs --context=dev --namespace=web --all-containers --max-log-requests=80 \
             --selector=app=web --prefix --tail=500 --follow --timestamps"
        );
        let labels = LogRange::ALL.map(LogRange::label);
        assert_eq!(labels, ["tail", "head", "1m", "5m", "15m", "30m", "1h"]);
    }
}
