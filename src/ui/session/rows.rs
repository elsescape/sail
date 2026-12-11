//! Filtering, sorting and selecting rows.

use gpui::{Context, ScrollStrategy};

use super::Session;
use crate::k8s::{CATALOG, ObjectRef, Row, SortOrder};

#[derive(Clone, PartialEq)]
pub(super) struct RowKey {
    namespace: Option<String>,
    name: String,
}

impl RowKey {
    pub(super) fn of(row: &Row) -> Self {
        Self {
            namespace: row.namespace.clone(),
            name: row.name.clone(),
        }
    }
}

impl Session {
    /// Reapplies the filter and finds the selected object again.
    pub(super) fn update_rows(&mut self, cx: &mut Context<Self>) {
        let filter = self.filter.read(cx).text();
        self.visible = (0..self.table.rows.len())
            .filter(|&ix| self.table.rows[ix].matches(filter))
            .collect();
        let found = self.selected_key.as_ref().and_then(|key| {
            self.visible
                .iter()
                .position(|&ix| RowKey::of(&self.table.rows[ix]) == *key)
        });
        match found {
            Some(position) => {
                self.selected = position;
                self.update_detail(cx);
            }
            // While loading there are no rows yet, so keep looking for the same object.
            None if self.loading => {}
            None => self.select(self.selected, cx),
        }
        cx.notify();
    }

    pub(super) fn select(&mut self, position: usize, cx: &mut Context<Self>) {
        self.selected = position.min(self.visible.len().saturating_sub(1));
        self.selected_key = self.selected_row().map(RowKey::of);
        self.table_scroll
            .scroll_to_item(self.selected, ScrollStrategy::Center);
        self.update_detail(cx);
        cx.notify();
    }

    pub(super) fn selected_row(&self) -> Option<&Row> {
        self.table.rows.get(*self.visible.get(self.selected)?)
    }

    /// What to act on. For a container, that is its pod.
    pub(super) fn selected_object(&self) -> Option<ObjectRef> {
        let row = self.selected_row()?;
        if let Some(pod) = &self.view.query.pod {
            return Some(ObjectRef {
                resource: CATALOG[0].resource(),
                namespace: self.view.query.namespace.clone(),
                name: pod.clone(),
                container: Some(row.name.clone()),
            });
        }
        Some(ObjectRef {
            resource: self.view.resource.clone(),
            namespace: row.namespace.clone(),
            name: row.name.clone(),
            container: None,
        })
    }

    /// Shows the selected object in the panes beside the table.
    pub(super) fn update_detail(&mut self, cx: &mut Context<Self>) {
        let target = self.cluster().cloned().zip(self.selected_object());
        self.detail.update(cx, |detail, cx| match target {
            // All containers share the details of their pod.
            Some((cluster, object)) => {
                let container = None;
                detail.show_object(
                    cluster,
                    ObjectRef {
                        container,
                        ..object
                    },
                    cx,
                );
            }
            None => detail.clear(cx),
        });
        let target = self
            .cluster()
            .filter(|_| self.has_logs_pane())
            .cloned()
            .zip(self.selected_object());
        self.logs.update(cx, |logs, cx| match target {
            Some((cluster, object)) => logs.show_object(cluster, object, cx),
            None => logs.clear(cx),
        });
    }

    pub(super) fn sort_by(&mut self, column: &str, cx: &mut Context<Self>) {
        if self.table.column(column).is_none() {
            return;
        }
        let descending = self
            .sort
            .as_ref()
            .is_some_and(|sort| sort.column == column && !sort.descending);
        self.sort = Some(SortOrder {
            column: column.to_string(),
            descending,
        });
        self.apply_sort(cx);
    }

    pub(super) fn reverse_sort(&mut self, cx: &mut Context<Self>) {
        let sort = self.sort.get_or_insert_with(|| SortOrder {
            column: "NAME".into(),
            descending: false,
        });
        sort.descending = !sort.descending;
        self.apply_sort(cx);
    }

    pub(super) fn apply_sort(&mut self, cx: &mut Context<Self>) {
        self.table.sort(self.sort.as_ref());
        self.update_rows(cx);
    }
}
