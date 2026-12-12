//! Moving between views, and back.

use gpui::{Context, SharedString};

use super::{Pane, Session, bottom::BottomTab, rows::RowKey};
use crate::{
    k8s::{self, CATALOG, ListQuery, Resource, Table},
    settings,
    ui::{detail::Detail, logs::Logs, manifest::Manifest},
};

/// How many namespaces have a key of their own.
const MAX_FAVORITES: usize = 9;

/// What the table lists.
#[derive(Clone)]
pub(super) struct View {
    pub(super) resource: Resource,
    pub(super) query: ListQuery,
    /// The object this view was opened from, such as `deployments/web`.
    pub(super) origin: Option<SharedString>,
}

/// A view to go back to, with the row and filter the user left it at.
pub(super) struct HistoryEntry {
    pub(super) view: View,
    pub(super) filter: String,
    pub(super) selected: Option<RowKey>,
}

impl Session {
    /// Lists `resource`, in `namespace` if given or else where the user already is.
    pub fn open_resource(
        &mut self,
        resource: Resource,
        namespace: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let view = View {
            resource,
            query: ListQuery {
                namespace: namespace.or_else(|| self.chosen_namespace()),
                ..Default::default()
            },
            origin: None,
        };
        self.navigate(view, cx);
    }

    /// The view that the user chose, rather than that of an object they opened.
    pub(super) fn chosen_view(&self) -> &View {
        let views = self.history.iter().map(|entry| &entry.view);
        let mut views = views.chain([&self.view]).rev();
        let chosen = views.find(|view| view.origin.is_none());
        chosen.unwrap_or(&self.view)
    }

    fn chosen_namespace(&self) -> Option<String> {
        self.chosen_view().query.namespace.clone()
    }

    /// Switches namespace; `None` shows all of them.
    pub fn set_namespace(&mut self, namespace: Option<String>, cx: &mut Context<Self>) {
        let mut view = self.view.clone();
        view.query = ListQuery {
            namespace,
            ..Default::default()
        };
        view.origin = None;
        // Choosing a namespace while looking at cluster-wide resources, or into a pod, means "show
        // me what is in it", so fall back to pods.
        if !view.resource.namespaced
            || view.resource.is_containers()
            || view.resource.is_managed()
            || view.resource.is_revisions()
        {
            view.resource = CATALOG[0].resource();
        }
        self.navigate(view, cx);
    }

    pub(super) fn navigate(&mut self, view: View, cx: &mut Context<Self>) {
        if view.origin.is_none()
            && let Some(namespace) = &view.query.namespace
        {
            self.remember_namespace(namespace.clone(), cx);
        }
        let current = self.leave_view(cx);
        self.history.push(current);
        self.future.clear();
        self.view = view;
        self.filter.update(cx, |filter, cx| filter.set_text("", cx));
        self.take_labels(cx);
        self.reset_table(cx);
    }

    /// Gives a namespace a key of its own.
    pub(super) fn remember_namespace(&mut self, namespace: String, cx: &mut Context<Self>) {
        if !self.favorites.contains(&namespace) {
            if self.favorites.len() == MAX_FAVORITES {
                self.favorites.remove(0);
            }
            self.favorites.push(namespace);
            settings::set_namespaces(&self.context, self.favorites.clone(), cx);
        }
    }

    /// What to remember of the current view.
    fn leave_view(&mut self, cx: &mut Context<Self>) -> HistoryEntry {
        HistoryEntry {
            view: self.view.clone(),
            filter: self.filter.read(cx).text().to_string(),
            selected: self.selected_key.take(),
        }
    }

    fn return_to(&mut self, entry: HistoryEntry, cx: &mut Context<Self>) {
        self.view = entry.view;
        self.selected_key = entry.selected;
        self.filter
            .update(cx, |filter, cx| filter.set_text(entry.filter, cx));
        self.take_labels(cx);
        self.reset_table(cx);
    }

    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.history.pop() {
            let current = self.leave_view(cx);
            self.future.push(current);
            self.return_to(entry, cx);
        }
    }

    pub(super) fn go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.future.pop() {
            let current = self.leave_view(cx);
            self.history.push(current);
            self.return_to(entry, cx);
        }
    }

    /// Switches back and forth between two views.
    pub(super) fn go_to_last_view(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.history.pop() {
            let current = self.leave_view(cx);
            self.history.push(current);
            self.future.clear();
            self.return_to(entry, cx);
        }
    }

    pub(super) fn reset_table(&mut self, cx: &mut Context<Self>) {
        self.table = Table::default();
        self.visible.clear();
        self.column_widths.clear();
        self.selected = 0;
        self.marked.clear();
        self.sort = None;
        self.error = None;
        self.loading = true;
        self.opening = None;
        self.focus_pane(Pane::Table, cx);
        self.detail.update(cx, Detail::clear);
        self.logs.update(cx, Logs::clear);
        self.manifest.update(cx, Manifest::clear);
        self.reload(cx);
    }

    /// Opens what is inside the selected object, the way k9s does on enter.
    pub(super) fn open_selected(&mut self, cx: &mut Context<Self>) {
        let Some(object) = self.selected_object() else {
            return;
        };
        let origin = format!("{}/{}", object.resource.plural, object.name);
        let inside = move |resource, query| View {
            resource,
            query,
            origin: Some(origin.into()),
        };
        match object.resource.qualified_name().as_str() {
            _ if object.container.is_some() => {
                self.show_tab(BottomTab::Logs, cx);
                self.focus_pane(Pane::Bottom, cx);
            }
            "pods" => {
                let query = ListQuery {
                    namespace: object.namespace,
                    pod: Some(object.name),
                    ..Default::default()
                };
                self.navigate(inside(Resource::containers(), query), cx);
            }
            "namespaces" => self.set_namespace(Some(object.name), cx),
            "releases.helm.sh" => {
                let query = ListQuery {
                    namespace: object.namespace,
                    release: Some(object.name),
                    ..Default::default()
                };
                self.navigate(inside(Resource::revisions(), query), cx);
            }
            "applications.argoproj.io" => {
                let query = ListQuery {
                    namespace: object.namespace,
                    app: Some(object.name),
                    ..Default::default()
                };
                self.navigate(inside(Resource::managed(), query), cx);
            }
            "applicationsets.argoproj.io" => {
                let applications = Resource {
                    plural: "applications".into(),
                    singular: "application".into(),
                    kind: "Application".into(),
                    short_names: vec!["app".into(), "apps".into()],
                    ..object.resource.clone()
                };
                let query = ListQuery {
                    namespace: object.namespace,
                    owner: Some(format!("ApplicationSet/{}", object.name)),
                    ..Default::default()
                };
                self.navigate(inside(applications, query), cx);
            }
            "nodes" => {
                let query = ListQuery {
                    field_selector: Some(format!("spec.nodeName={}", object.name)),
                    ..Default::default()
                };
                self.navigate(inside(CATALOG[0].resource(), query), cx);
            }
            _ if object.resource.selects_pods() => {
                self.open_selected_by_selector(CATALOG[0].resource(), cx);
            }
            _ => self.focus_pane(Pane::Detail, cx),
        }
    }

    /// Lists what the selected object selects by label.
    pub(super) fn open_selected_by_selector(&mut self, resource: Resource, cx: &mut Context<Self>) {
        let (Some(object), Some(cluster)) = (self.selected_object(), self.cluster().cloned())
        else {
            return;
        };
        let origin = format!("{}/{}", object.resource.plural, object.name);
        self.opening = Some(cx.spawn(async move |this, cx| {
            let namespace = object.namespace.clone();
            let selector = k8s::spawn(async move { cluster.pod_selector(&object).await }).await;
            this.update(cx, |this, cx| match selector {
                Ok(selector) => {
                    let query = ListQuery {
                        namespace,
                        label_selector: Some(selector),
                        ..Default::default()
                    };
                    let origin = Some(origin.into());
                    let view = View {
                        resource,
                        query,
                        origin,
                    };
                    this.navigate(view, cx);
                }
                Err(error) => {
                    this.error = Some(format!("{error:#}").into());
                    cx.notify();
                }
            })
            .ok();
        }));
    }
}
