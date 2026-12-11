//! Reading logs as they are written, through `kubectl`.

use anyhow::{Result, anyhow};
use tokio::{
    sync::mpsc::{Receiver, Sender, channel},
    task::JoinHandle,
};

use super::{
    ObjectRef,
    process::{Lines, SharedChild},
    runtime::RUNTIME,
};

/// How many lines may wait to be shown before `kubectl` has to wait too.
const MAX_WAITING: usize = 4096;
/// How many bytes are shown at once.
const MAX_BATCH: usize = 1 << 20;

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

    fn kubectl_args(self) -> Vec<String> {
        let mut args = match self.range {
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
        if self.timestamps {
            args.push("--timestamps".into());
        }
        args
    }
}

/// Logs that are read until this is dropped.
pub struct LogStream {
    lines: Receiver<Result<String>>,
    /// What is left to tell after the lines before it.
    error: Option<anyhow::Error>,
    child: SharedChild,
    work: JoinHandle<()>,
}

impl LogStream {
    pub(super) fn start(context: &str, object: &ObjectRef, options: LogOptions) -> Self {
        let args = kubectl_args(context, object, options);
        let (sender, lines) = channel(MAX_WAITING);
        let child = SharedChild::default();
        let shared = child.clone();
        let work = RUNTIME.spawn(async move {
            if let Err(error) = read(&args, &shared, &sender).await {
                sender.send(Err(error)).await.ok();
            }
        });
        Self {
            lines,
            error: None,
            child,
            work,
        }
    }

    /// Waits for more lines. There are no more after `None`.
    pub async fn next(&mut self) -> Option<Result<String>> {
        if let Some(error) = self.error.take() {
            return Some(Err(error));
        }
        let mut text = match self.lines.recv().await? {
            Ok(line) => line,
            Err(error) => return Some(Err(error)),
        };
        while text.len() < MAX_BATCH {
            match self.lines.try_recv() {
                Ok(Ok(line)) => text += &line,
                Ok(Err(error)) => {
                    self.error = Some(error);
                    break;
                }
                Err(_) => break,
            }
        }
        Some(Ok(text))
    }
}

impl Drop for LogStream {
    fn drop(&mut self) {
        self.work.abort();
        self.child.kill();
    }
}

/// Reads until `kubectl` ends, which is an error if it says so.
async fn read(args: &[String], child: &SharedChild, sender: &Sender<Result<String>>) -> Result<()> {
    let (output, errors) = child.start(args)?;
    let mut error = String::new();
    let (mut output, mut errors) = (Lines::of(output), Lines::of(errors));
    tokio::join!(
        async {
            while let Some(mut line) = output.next().await {
                if !line.ends_with('\n') {
                    line.push('\n');
                }
                sender.send(Ok(line)).await.ok();
            }
        },
        async {
            while let Some(line) = errors.next().await {
                error += &line;
            }
        },
    );
    if child.finish().await {
        return Ok(());
    }
    Err(anyhow!("{}", error.trim()))
}

fn kubectl_args(context: &str, object: &ObjectRef, options: LogOptions) -> Vec<String> {
    let mut args = vec!["logs".into(), format!("--context={context}")];
    if let Some(namespace) = &object.namespace {
        args.push(format!("--namespace={namespace}"));
    }
    match object.container_flag() {
        Some(container) => args.push(container),
        // By default it refuses to follow many.
        None => args.extend(["--all-containers".into(), "--max-log-requests=50".into()]),
    }
    args.extend(options.kubectl_args());
    args.push("--".into());
    args.push(object.slash_name());
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    #[test]
    fn kubectl_arguments() {
        let options = LogOptions::default();
        assert_eq!(options.kubectl_args(), ["--tail=500", "--follow"]);
        let options = LogOptions {
            range: LogRange::ALL[3],
            previous: true,
            timestamps: true,
        };
        assert_eq!(
            options.kubectl_args().join(" "),
            "--since=5m --tail=5000 --previous --ignore-errors --timestamps"
        );
        let object = ObjectRef {
            resource: CATALOG[0].resource(),
            namespace: Some("web".into()),
            name: "api".into(),
            container: None,
        };
        assert_eq!(
            kubectl_args("dev", &object, LogOptions::default()).join(" "),
            "logs --context=dev --namespace=web --all-containers --max-log-requests=50 \
             --tail=500 --follow -- pods/api"
        );
        let labels = LogRange::ALL.map(LogRange::label);
        assert_eq!(labels, ["tail", "head", "1m", "5m", "15m", "30m", "1h"]);
    }
}
