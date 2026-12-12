//! Keeping a list up to date as the API server tells of changes, as k9s does, rather than
//! asking for all of it again and again.

use std::time::Duration;

use anyhow::{Context as _, Result};
use futures::StreamExt;
use k8s_openapi::jiff::Timestamp;
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    task::JoinHandle,
    time::{Instant, sleep, sleep_until, timeout},
};

use super::{
    Cluster, ListQuery, Resource, Table,
    runtime::RUNTIME,
    table::parse::{WatchEvent, parse_watch_event},
    usage::UsageByName,
};

/// How long the server keeps a watch open. The list is read again after, which also brings
/// times such as "5m ago" up to date.
const WATCH_SECONDS: u64 = 60;
/// How long a watch may say nothing before it is taken for broken.
const SILENCE: Duration = Duration::from_secs(WATCH_SECONDS + 30);
/// How long changes are gathered, so that many at once are drawn once.
const BATCH: Duration = Duration::from_millis(100);
/// metrics-server measures every 15s, unless told otherwise.
const METRICS_INTERVAL: Duration = Duration::from_secs(10);
/// How often to list where watching is not possible, as k9s does.
const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Failing requests are retried more slowly, as each may run a credential plugin.
const RETRY_INTERVAL: Duration = Duration::from_secs(20);

/// The rows of a list, each time they change.
pub struct TableWatch {
    tables: UnboundedReceiver<Result<Table>>,
    work: JoinHandle<()>,
}

impl TableWatch {
    pub(super) fn start(cluster: Cluster, resource: Resource, query: ListQuery) -> Self {
        let (sender, tables) = unbounded_channel();
        let watcher = Watcher {
            with_namespace: resource.namespaced && query.namespace.is_none(),
            has_usage: matches!(resource.qualified_name().as_str(), "pods" | "nodes"),
            cluster,
            resource,
            query,
            sender,
            table: Table::default(),
            usage: None,
            metrics_due: Instant::now(),
            has_young: false,
        };
        Self {
            tables,
            work: RUNTIME.spawn(watcher.run()),
        }
    }

    /// Waits for the rows to change, and gives the latest. Nothing more comes after `None`.
    pub async fn next(&mut self) -> Option<Result<Table>> {
        let mut latest = self.tables.recv().await?;
        while let Ok(table) = self.tables.try_recv() {
            latest = table;
        }
        Some(latest)
    }
}

impl Drop for TableWatch {
    fn drop(&mut self) {
        self.work.abort();
    }
}

struct Watcher {
    cluster: Cluster,
    resource: Resource,
    query: ListQuery,
    with_namespace: bool,
    /// Whether what is used comes with the rows.
    has_usage: bool,
    sender: UnboundedSender<Result<Table>>,
    /// All the rows, as the server has them.
    table: Table,
    usage: Option<UsageByName>,
    metrics_due: Instant,
    /// Whether some ages are shown to the second.
    has_young: bool,
}

impl Watcher {
    async fn run(mut self) {
        let mut can_watch = true;
        loop {
            let started = Instant::now();
            let wait = match self.list().await {
                Ok(Some(version)) if can_watch => match self.watch(&version).await {
                    // List again, and watch from there.
                    Ok(()) => Duration::ZERO,
                    // Perhaps only listing is allowed; then that will do.
                    Err(_) => {
                        can_watch = false;
                        POLL_INTERVAL
                    }
                },
                // A list that takes long is large, and asked for less often.
                Ok(_) => POLL_INTERVAL.max(started.elapsed() * 2),
                Err(error) => {
                    self.sender.send(Err(error)).ok();
                    RETRY_INTERVAL
                }
            };
            if self.sender.is_closed() {
                return;
            }
            sleep(wait).await;
        }
    }

    /// Reads all the rows, and says where to watch them from.
    async fn list(&mut self) -> Result<Option<String>> {
        let path = self.query.path(&self.resource);
        let measures = self.has_usage && self.metrics_due <= Instant::now();
        let (json, usage) = tokio::join!(self.cluster.get_table(&path), async {
            match measures {
                true => self.measure().await,
                false => None,
            }
        });
        if measures {
            self.take_usage(usage);
        }
        let listed =
            Table::parse_list(&json?, self.with_namespace).context("unexpected list response")?;
        self.table = listed.table;
        self.send();
        Ok(listed.resource_version)
    }

    /// Follows changes until the watch is over. Fails if it cannot start.
    async fn watch(&mut self, version: &str) -> Result<()> {
        let path = watch_path(&self.query.path(&self.resource), version);
        let mut lines = self.cluster.watch_lines(&path).await?;
        let mut flush_at = None;
        loop {
            tokio::select! {
                line = timeout(SILENCE, lines.next()) => {
                    let Ok(Some(Ok(line))) = line else {
                        return Ok(());
                    };
                    match parse_watch_event(&line, self.with_namespace) {
                        Ok(WatchEvent::Error(_)) | Err(_) => return Ok(()),
                        Ok(event) => {
                            if self.table.apply(event) {
                                flush_at.get_or_insert_with(|| Instant::now() + BATCH);
                            }
                        }
                    }
                }
                () = sleep_until(flush_at.unwrap_or_else(Instant::now)), if flush_at.is_some() => {
                    flush_at = None;
                    self.send();
                }
                usage = async {
                    sleep_until(self.metrics_due).await;
                    self.measure().await
                }, if self.has_usage => {
                    self.take_usage(usage);
                    self.send();
                }
                () = sleep(Duration::from_secs(1)), if self.has_young => self.send(),
            }
            if self.sender.is_closed() {
                return Ok(());
            }
        }
    }

    async fn measure(&self) -> Option<UsageByName> {
        self.cluster
            .usage_by_name(&self.resource, &self.query)
            .await
    }

    fn take_usage(&mut self, usage: Option<UsageByName>) {
        self.metrics_due = Instant::now() + METRICS_INTERVAL;
        // What was used a moment ago is better than nothing.
        if usage.is_some() {
            self.usage = usage;
        }
    }

    /// Sends on the rows that are asked for, with what they use.
    fn send(&mut self) {
        let mut table = self.table.clone();
        if let Some(owner) = &self.query.owner {
            table.rows.retain(|row| row.owners.contains(owner));
        }
        self.has_young = table.update_ages(Timestamp::now());
        if let Some(usage) = &self.usage {
            table.add_usage(usage);
        }
        self.sender.send(Ok(table)).ok();
    }
}

/// The path that watches a list from `version` on.
fn watch_path(list: &str, version: &str) -> String {
    let separator = if list.contains('?') { '&' } else { '?' };
    format!("{list}{separator}watch=1&resourceVersion={version}&timeoutSeconds={WATCH_SECONDS}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watches_from_a_version() {
        assert_eq!(
            watch_path("/api/v1/pods", "7"),
            "/api/v1/pods?watch=1&resourceVersion=7&timeoutSeconds=60"
        );
        assert_eq!(
            watch_path("/api/v1/pods?labelSelector=a%3Db", "7"),
            "/api/v1/pods?labelSelector=a%3Db&watch=1&resourceVersion=7&timeoutSeconds=60"
        );
    }
}
