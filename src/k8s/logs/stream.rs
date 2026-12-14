//! Reading logs, and going on with those of the next container when one ends.

use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use k8s_openapi::jiff::Timestamp;
use tokio::{
    sync::mpsc::{Receiver, Sender, channel},
    task::JoinHandle,
    time::sleep,
};

use super::{
    LogOptions, is_of_pods, kubectl_args,
    plain::plain,
    progress::{containers_of_pods, has_ended, has_new_run, runs, runs_of_pods},
    seen::{Seen, split_prefix, split_time},
};
use crate::k8s::{
    Cluster, ObjectRef,
    process::{Lines, SharedChild},
    runtime::RUNTIME,
};

/// How many lines may wait to be shown before `kubectl` has to wait too.
const MAX_WAITING: usize = 4096;
/// How many bytes are shown at once.
const MAX_BATCH: usize = 1 << 20;
/// How long to wait before trying again: longer each time that it does not help.
const MIN_PAUSE: Duration = Duration::from_secs(1);
const MAX_PAUSE: Duration = Duration::from_secs(15);
/// How long `kubectl` has to run for it to have worked.
const SETTLED: Duration = Duration::from_secs(10);
/// How long `kubectl` takes to fail, if it does.
const CONNECTING: Duration = Duration::from_secs(2);
/// Room for pods that start while `kubectl` reads the others.
const SPARE_STREAMS: usize = 20;
/// How often to look for containers that have restarted.
const WATCH_INTERVAL: Duration = Duration::from_secs(5);
const RESUMED: &str = "──── reconnected ────\n";

#[derive(Debug)]
pub enum LogEvent {
    /// Whole lines.
    Lines(String),
    /// Lines are being read, though there may be none yet.
    Connected,
    /// Nothing can be read for now, maybe because of an error.
    Waiting(Option<String>),
}

/// Logs that are read until this is dropped.
pub struct LogStream {
    events: Receiver<Result<LogEvent>>,
    /// What came after the lines before it.
    next: Option<Result<LogEvent>>,
    child: SharedChild,
    work: JoinHandle<()>,
}

impl LogStream {
    pub(in crate::k8s) fn start(cluster: Cluster, object: ObjectRef, options: LogOptions) -> Self {
        let (sender, events) = channel(MAX_WAITING);
        let child = SharedChild::default();
        let reader = Reader {
            cluster,
            object,
            labels: None,
            options,
            child: child.clone(),
            sender,
            seen: Seen::default(),
        };
        let work = RUNTIME.spawn(reader.run());
        Self {
            events,
            next: None,
            child,
            work,
        }
    }

    /// Waits for what happens next. Nothing more will after `None`.
    pub async fn next(&mut self) -> Option<Result<LogEvent>> {
        let first = match self.next.take() {
            Some(event) => event,
            None => self.events.recv().await?,
        };
        let Ok(LogEvent::Lines(mut text)) = first else {
            return Some(first);
        };
        while text.len() < MAX_BATCH {
            match self.events.try_recv() {
                Ok(Ok(LogEvent::Lines(lines))) => text += &lines,
                Ok(event) => {
                    self.next = Some(event);
                    break;
                }
                Err(_) => break,
            }
        }
        Some(Ok(LogEvent::Lines(text)))
    }
}

impl Drop for LogStream {
    fn drop(&mut self) {
        self.work.abort();
        self.child.kill();
    }
}

struct Reader {
    cluster: Cluster,
    object: ObjectRef,
    /// Those of the pods of `object`, which are read together.
    labels: Option<String>,
    options: LogOptions,
    child: SharedChild,
    sender: Sender<Result<LogEvent>>,
    seen: Seen,
}

impl Reader {
    async fn run(mut self) {
        if is_of_pods(&self.object) {
            match self.find_pods().await {
                Ok(labels) => self.labels = Some(labels),
                Err(error) => {
                    self.sender.send(Err(error)).await.ok();
                    return;
                }
            }
        }
        if !self.options.follows() {
            if let Err(error) = self.read(None).await {
                self.sender.send(Err(error)).await.ok();
            }
            return;
        }
        let mut pause = MIN_PAUSE;
        loop {
            let started = Instant::now();
            let since = self.seen.resume();
            let error = self.read_until_restart(since).await.err();
            if self.has_ended().await {
                if let Some(error) = error {
                    self.sender.send(Err(error)).await.ok();
                }
                return;
            }
            let error = error.map(|error| format!("{error:#}"));
            self.send(LogEvent::Waiting(error)).await;
            if started.elapsed() > SETTLED {
                pause = MIN_PAUSE;
            }
            sleep(pause).await;
            pause = (pause * 2).min(MAX_PAUSE);
        }
    }

    /// The labels of the pods of the object, trying again while it cannot be read.
    async fn find_pods(&self) -> Result<String> {
        let mut pause = MIN_PAUSE;
        loop {
            match self.cluster.get_object(&self.object).await {
                Ok(json) => {
                    return crate::k8s::selector::parse_pod_selector(&json)?
                        .ok_or_else(|| anyhow!("{} does not select any pods", self.object.name));
                }
                Err(error) => {
                    self.send(LogEvent::Waiting(Some(format!("{error:#}"))))
                        .await
                }
            }
            sleep(pause).await;
            pause = (pause * 2).min(MAX_PAUSE);
        }
    }

    async fn send(&self, event: LogEvent) {
        self.sender.send(Ok(event)).await.ok();
    }

    /// Whether there is no point in trying again.
    async fn has_ended(&self) -> bool {
        match self.cluster.get_object(&self.object).await {
            Ok(json) => has_ended(&self.object, &json).unwrap_or(false),
            // A pod of a stateful set comes back with the same name.
            Err(_) => false,
        }
    }

    /// Reads until `kubectl` ends, or misses a container that has restarted.
    async fn read_until_restart(&mut self, since: Option<Timestamp>) -> Result<()> {
        let restart = restart(
            self.cluster.clone(),
            self.object.clone(),
            self.labels.clone(),
        );
        let child = self.child.clone();
        let result = tokio::select! {
            result = self.read(since) => result,
            () = restart => Ok(()),
        };
        child.kill();
        result
    }

    /// Reads until `kubectl` ends, which is an error if it says so.
    async fn read(&mut self, since: Option<Timestamp>) -> Result<()> {
        // Without as many as there are, `kubectl` reads none of them.
        let mut streams = 0;
        if let Some(labels) = &self.labels {
            let pods = self
                .cluster
                .pods_with_labels(self.object.namespace.as_deref(), labels)
                .await?;
            streams = containers_of_pods(&pods)? + SPARE_STREAMS;
        }
        let args = kubectl_args(
            self.cluster.context(),
            &self.object,
            self.labels.as_deref(),
            streams,
            self.options,
            since,
        );
        let (output, errors) = self.child.start(self.cluster.context(), &args)?;
        let mut error = String::new();
        let mut is_new = since.is_none();
        let (mut output, mut errors) = (Lines::of(output), Lines::of(errors));
        let sender = self.sender.clone();
        let announce = async {
            sleep(CONNECTING).await;
            sender.send(Ok(LogEvent::Connected)).await.ok();
            std::future::pending::<()>().await;
        };
        let read = async {
            tokio::join!(
                async {
                    while let Some(line) = output.next().await {
                        let Some(line) = self.shown(line) else {
                            continue;
                        };
                        if !std::mem::replace(&mut is_new, true) {
                            self.send(LogEvent::Lines(RESUMED.into())).await;
                        }
                        self.send(LogEvent::Lines(line)).await;
                    }
                },
                async {
                    while let Some(line) = errors.next().await {
                        error += &line;
                    }
                },
            );
        };
        tokio::select! {
            () = read => {}
            () = announce => {}
        }
        if self.child.finish().await {
            return Ok(());
        }
        Err(anyhow!("{}", error.trim()))
    }

    /// What to show of a line, unless it was shown before.
    fn shown(&mut self, mut line: String) -> Option<String> {
        if !line.ends_with('\n') {
            line.push('\n');
        }
        if !self.options.follows() {
            return Some(plain(&line).into_owned());
        }
        if !self.seen.accept(&line) {
            return None;
        }
        let (prefix, rest) = split_prefix(&line);
        match split_time(rest) {
            Some((_, text)) if !self.options.timestamps => Some(format!("{prefix}{}", plain(text))),
            _ => Some(plain(&line).into_owned()),
        }
    }
}

/// Waits until one of several containers has restarted, as `kubectl` goes on without it.
async fn restart(cluster: Cluster, object: ObjectRef, labels: Option<String>) {
    if let Some(labels) = labels {
        return new_pod(cluster, object, labels).await;
    }
    let is_pod = object.resource.qualified_name() == "pods" && object.container.is_none();
    if !is_pod {
        return std::future::pending().await;
    }
    let mut before: Option<Vec<_>> = None;
    loop {
        // Those that cannot be read now may be later.
        if let Ok(json) = cluster.get_object(&object).await
            && let Ok(now) = runs(&json)
        {
            match &before {
                Some(before) if has_new_run(before, &now) => return,
                // Then it ends with the only one.
                None if now.len() == 1 => return std::future::pending().await,
                _ => before = Some(now),
            }
        }
        sleep(WATCH_INTERVAL).await;
    }
}

/// Waits until a pod with `labels` has a container that did not run before, such as a new pod,
/// which `kubectl` would not read.
async fn new_pod(cluster: Cluster, object: ObjectRef, labels: String) {
    let mut before: Option<Vec<_>> = None;
    loop {
        let json = cluster
            .pods_with_labels(object.namespace.as_deref(), &labels)
            .await;
        if let Ok(now) = json.and_then(|json| runs_of_pods(&json)) {
            match &before {
                Some(before) if has_new_run(before, &now) => return,
                _ => before = Some(now),
            }
        }
        sleep(WATCH_INTERVAL).await;
    }
}
