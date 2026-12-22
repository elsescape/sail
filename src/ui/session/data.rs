//! Connecting to the cluster and keeping the rows up to date.

use std::time::{Duration, Instant};

use gpui::Context;

use super::{Connection, Session, View, rows::labels_in, table::column_widths};
use crate::k8s::{self, Cluster, Table};

/// For lists that cannot be watched: as often as k9s, so that a restart or a deletion shows soon.
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
/// Failing requests are retried more slowly, as each may run a credential plugin.
const RETRY_INTERVAL: Duration = Duration::from_secs(20);
/// How long typing a label selector must pause before the server is asked.
const LABELS_DELAY: Duration = Duration::from_millis(400);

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

    /// Connects again, as the way to the cluster changed.
    pub fn reconnect(&mut self, cx: &mut Context<Self>) {
        self.connection = Connection::Idle;
        self.connect(cx);
    }

    /// Lists the current view now, and keeps it up to date while the tab is on screen.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.listing = None;
        let Some(cluster) = self.cluster().filter(|_| self.active).cloned() else {
            return;
        };
        // Its jump host was changed elsewhere, such as in the settings.
        if cluster.is_reached_otherwise() {
            self.reconnect(cx);
            return;
        }
        let View {
            resource, query, ..
        } = self.view.clone();
        let query = query.with_labels(self.labels.as_deref());
        if Cluster::can_watch(&resource, &query) {
            let mut tables = cluster.watch(&resource, &query);
            self.listing = Some(cx.spawn(async move |this, cx| {
                while let Some(result) = tables.next().await {
                    if this
                        .update(cx, |this, cx| this.set_table(result, cx))
                        .is_err()
                    {
                        return;
                    }
                }
            }));
            return;
        }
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

    /// The label selector that the filter now holds, if it differs from the one applied.
    fn changed_labels(&self, cx: &Context<Self>) -> Option<Option<String>> {
        let labels = labels_in(self.filter.read(cx).text())
            .filter(|labels| !labels.is_empty())
            .map(str::to_string);
        (labels != self.labels).then_some(labels)
    }

    /// Takes on the label selector of the filter without listing again, for a view that is about
    /// to be listed anyway.
    pub(super) fn take_labels(&mut self, cx: &Context<Self>) {
        if let Some(labels) = self.changed_labels(cx) {
            self.labels = labels;
        }
    }

    /// Lists again with the label selector of the filter, once the user stops typing it.
    pub(super) fn apply_labels_soon(&mut self, cx: &mut Context<Self>) {
        if self.changed_labels(cx).is_none() {
            return;
        }
        self.listing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LABELS_DELAY).await;
            this.update(cx, |this, cx| {
                if let Some(labels) = this.changed_labels(cx) {
                    this.labels = labels;
                    this.loading = true;
                }
                // This took the place of the listing, which must go on either way.
                this.reload(cx);
            })
            .ok();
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
                self.table.sort(self.sort_order().as_ref());
                self.update_rows(cx);
            }
            // Keep showing the last rows, with the error above them.
            Err(error) => self.error = Some(format!("{error:#}").into()),
        }
        cx.notify();
    }
}
