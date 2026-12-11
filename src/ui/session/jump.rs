//! Jumping from an object to what it has to do with.

use gpui::Context;

use super::{Session, navigation::View};
use crate::k8s::{self, CATALOG, ListQuery, Resource};

impl Session {
    /// Opens the only object of `resource` called `name`.
    fn open_object(
        &mut self,
        resource: Resource,
        namespace: Option<String>,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let view = View {
            resource,
            query: ListQuery {
                namespace,
                field_selector: Some(format!("metadata.name={name}")),
                ..Default::default()
            },
            origin: Some(name.to_string().into()),
        };
        self.navigate(view, cx);
    }

    /// Opens what the selected object belongs to, such as the replica set of a pod.
    pub(super) fn jump_to_owner(&mut self, cx: &mut Context<Self>) {
        let (Some(cluster), Some(object)) = (self.cluster().cloned(), self.selected_object())
        else {
            return;
        };
        self.opening = Some(cx.spawn(async move |this, cx| {
            let namespace = object.namespace.clone();
            let owner = k8s::spawn(async move { cluster.owner(&object).await }).await;
            this.update(cx, |this, cx| {
                let owner = match owner {
                    Ok(Some(owner)) => owner,
                    Ok(None) => return this.notify_user("it has no owner".into(), true, cx),
                    Err(error) => return this.notify_user(format!("{error:#}"), true, cx),
                };
                let found = this
                    .resources
                    .iter()
                    .find(|resource| resource.kind == owner.kind && resource.group == owner.group);
                match found.cloned() {
                    Some(resource) => {
                        let namespace = namespace.filter(|_| resource.namespaced);
                        this.open_object(resource, namespace, &owner.name, cx);
                    }
                    None => {
                        let text = format!("cannot list a {}", owner.kind);
                        this.notify_user(text, true, cx);
                    }
                }
            })
            .ok();
        }));
    }

    /// Opens the node that the selected pod runs on.
    pub(super) fn show_node(&mut self, cx: &mut Context<Self>) {
        if self.view.resource.qualified_name() != "pods" {
            return;
        }
        let column = self.table.column("NODE");
        let node = self
            .selected_row()
            .zip(column)
            .and_then(|(row, column)| row.cells.get(column).cloned())
            .filter(|node| !node.is_empty() && node != "<none>");
        let nodes = CATALOG
            .iter()
            .map(|entry| entry.resource())
            .find(|resource| resource.plural == "nodes");
        if let (Some(node), Some(nodes)) = (node, nodes) {
            self.open_object(nodes, None, &node, cx);
        }
    }

    /// Opens the replica sets of the selected deployment.
    pub(super) fn show_replica_sets(&mut self, cx: &mut Context<Self>) {
        if self.view.resource.qualified_name() != "deployments.apps" {
            return;
        }
        let sets = CATALOG
            .iter()
            .map(|entry| entry.resource())
            .find(|resource| resource.plural == "replicasets");
        if let Some(sets) = sets {
            self.open_selected_by_selector(sets, cx);
        }
    }

    /// Switches to the namespace of the selected row, or to the namespace that is selected.
    pub(super) fn warp_to_namespace(&mut self, cx: &mut Context<Self>) {
        let Some(namespace) = self.selected_row().and_then(|row| row.namespace.clone()) else {
            return;
        };
        let selected = self.selected_key.clone();
        self.set_namespace(Some(namespace), cx);
        self.selected_key = selected;
    }

    pub(super) fn use_namespace(&mut self, cx: &mut Context<Self>) {
        if self.view.resource.qualified_name() == "namespaces"
            && let Some(row) = self.selected_row()
        {
            let name = row.name.clone();
            self.set_namespace(Some(name), cx);
        }
    }

    /// Switches to one of the namespaces that were used before.
    pub(super) fn open_favorite_namespace(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(namespace) = self.favorites.get(ix).cloned() {
            self.set_namespace(Some(namespace), cx);
        }
    }
}
