//! Filtering, sorting and selecting rows.

use gpui::{Context, ScrollStrategy};

use super::{Session, bottom::BottomTab, table::is_faulty};
use crate::k8s::{CATALOG, ObjectRef, Row, SortOrder};

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct RowKey {
    namespace: Option<String>,
    name: String,
    /// A service and a deployment may share a name in a list of several kinds.
    kind: Option<(String, String)>,
}

impl RowKey {
    pub(super) fn of(row: &Row) -> Self {
        Self {
            namespace: row.namespace.clone(),
            name: row.name.clone(),
            kind: row.kind.clone(),
        }
    }
}

/// The label selector in a filter such as `-l app=web`, as in k9s. `Some("")` while it is typed.
pub(super) fn labels_in(filter: &str) -> Option<&str> {
    let rest = filter.trim_start().strip_prefix("-l")?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

impl Session {
    /// Reapplies the filter and finds the selected object again.
    pub(super) fn update_rows(&mut self, cx: &mut Context<Self>) {
        let filter = self.filter.read(cx).text();
        // The server already left out what the labels do not match.
        let filter = if labels_in(filter).is_some() {
            ""
        } else {
            filter
        };
        self.visible = (0..self.table.rows.len())
            .filter(|&ix| {
                let row = &self.table.rows[ix];
                row.matches(filter) && (!self.faults_only || is_faulty(&self.table, row))
            })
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
        self.object_at(self.selected)
    }

    pub(super) fn object_at(&self, position: usize) -> Option<ObjectRef> {
        let row = self.table.rows.get(*self.visible.get(position)?)?;
        // One of what an Argo CD application manages, of whatever kind.
        if let Some((group, kind)) = &row.kind {
            let resource = self
                .resources
                .iter()
                .find(|resource| resource.group == *group && resource.kind == *kind)?;
            return Some(ObjectRef {
                resource: resource.clone(),
                namespace: row.namespace.clone(),
                name: row.name.clone(),
                container: None,
            });
        }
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
        // All containers share the details and YAML of their pod.
        let whole = target.clone().map(|(cluster, object)| {
            let container = None;
            (
                cluster,
                ObjectRef {
                    container,
                    ..object
                },
            )
        });
        self.detail.update(cx, |detail, cx| match whole.clone() {
            Some((cluster, object)) => detail.show_object(cluster, object, cx),
            None => detail.clear(cx),
        });
        let visible = self.visible_tab();
        self.logs.update(cx, |logs, cx| {
            match target.filter(|_| visible == Some(BottomTab::Logs)) {
                Some((cluster, object)) => logs.show_object(cluster, object, cx),
                None => logs.clear(cx),
            }
        });
        self.manifest.update(cx, |manifest, cx| {
            let is_visible = visible == Some(BottomTab::Manifest) && !manifest.is_editing();
            match whole.filter(|_| is_visible) {
                Some((cluster, object)) => manifest.show_object(cluster, object, cx),
                None => manifest.clear(cx),
            }
        });
    }

    pub(super) fn sort_by(&mut self, column: &str, cx: &mut Context<Self>) {
        if self.table.column(column).is_none() {
            return;
        }
        let descending = match &self.sort {
            Some(sort) if sort.column == column => !sort.descending,
            // Those that use the most are of interest.
            _ => matches!(column, "CPU" | "MEM" | "%CPU" | "%MEM"),
        };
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

    /// The order chosen, or else the one that suits the list.
    pub(super) fn sort_order(&self) -> Option<SortOrder> {
        let latest_first = SortOrder {
            column: "REVISION".into(),
            descending: true,
        };
        (self.sort.clone()).or_else(|| self.view.resource.is_revisions().then_some(latest_first))
    }

    pub(super) fn apply_sort(&mut self, cx: &mut Context<Self>) {
        self.table.sort(self.sort_order().as_ref());
        self.update_rows(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_labels_in_the_filter() {
        assert_eq!(labels_in("-l app=web,tier!=db"), Some("app=web,tier!=db"));
        assert_eq!(labels_in(" -l  app in (a,b) "), Some("app in (a,b)"));
        assert_eq!(labels_in("-l"), Some(""));
        assert_eq!(labels_in("-lapp"), None);
        assert_eq!(labels_in("web"), None);
    }
}
