//! Connecting to the cluster and keeping the rows up to date.

use std::time::{Duration, Instant};

use gpui::Context;

use super::{Connection, Session, View, table::column_widths};
use crate::k8s::{self, Cluster, Table};

/// As often as k9s, so that a restart or a deletion shows soon.
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
/// Failing requests are retried more slowly, as each may run a credential plugin.
const RETRY_INTERVAL: Duration = Duration::from_secs(20);

impl Session {
    pub(super) fn connect(&mut self, cx: &mut Context<Self>) {
        self.connection = Connection::Connecting;
        self.error = None;
        self.loading = true;
        let context = self.context.clone();
        self.connecting = Some(cx.spawn(async move |this, cx| {
            let cluster = match k8s::spawn(Cluster::connect(context)).await {
                Ok(cluster) => cluster,
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.connection = Connection::Failed(format!("{error:#}").into());
                        this.loading = false;
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |this, cx| {
                let namespace = cluster.default_namespace().to_string();
                this.remember_namespace(namespace.clone(), cx);
                if !this.has_namespace {
                    this.view.query.namespace = Some(namespace);
                    this.has_namespace = true;
                }
                this.connection = Connection::Ready(cluster.clone());
                this.reload(cx);
            })
            .ok();
            // Without discovery the catalog's resources still work.
            if let Ok(resources) = k8s::spawn(async move { cluster.discover().await }).await {
                this.update(cx, |this, _| this.resources = resources).ok();
            }
        }));
        cx.notify();
    }

    /// Lists the current view now, and again at intervals while the tab is on screen.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.listing = None;
        let Some(cluster) = self.cluster().filter(|_| self.active).cloned() else {
            return;
        };
        let View {
            resource, query, ..
        } = self.view.clone();
        self.listing = Some(cx.spawn(async move |this, cx| {
            loop {
                let (cluster, resource, query) = (cluster.clone(), resource.clone(), query.clone());
                let started = Instant::now();
                let result = k8s::spawn(async move { cluster.list(&resource, &query).await }).await;
                // A list that takes long is large, and asked for less often.
                let interval = if result.is_ok() {
                    REFRESH_INTERVAL.max(started.elapsed() * 2)
                } else {
                    RETRY_INTERVAL
                };
                if this
                    .update(cx, |this, cx| this.set_table(result, cx))
                    .is_err()
                {
                    return;
                }
                cx.background_executor().timer(interval).await;
            }
        }));
    }

    pub(super) fn set_table(&mut self, result: anyhow::Result<Table>, cx: &mut Context<Self>) {
        self.loading = false;
        match result {
            Ok(table) => {
                self.error = None;
                self.table = table;
                self.prune_marks();
                self.column_widths = column_widths(&self.table);
                self.table.sort(self.sort.as_ref());
                self.update_rows(cx);
            }
            // Keep showing the last rows, with the error above them.
            Err(error) => self.error = Some(format!("{error:#}").into()),
        }
        cx.notify();
    }
}
