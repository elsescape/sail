//! One tab: a connection to a cluster and what is being looked at.

mod explorer;
mod header;
mod resource_table;

use std::time::Duration;

use gpui::{
    App, ClipboardItem, Context, DragMoveEvent, Empty, Entity, EntityId, FocusHandle, Focusable,
    ScrollStrategy, SharedString, Task, UniformListScrollHandle, Window, div, prelude::*, px, rgb,
};

use self::resource_table::column_widths;
use super::{
    commands::*,
    detail::{Detail, Mode},
    text_input::{self, TextInput},
    theme,
};
use crate::k8s::{self, CATALOG, Cluster, ListQuery, ObjectRef, Resource, Row, SortOrder, Table};

const REFRESH_INTERVAL: Duration = Duration::from_secs(5);
/// Failing requests are retried more slowly, as each may run a credential plugin.
const RETRY_INTERVAL: Duration = Duration::from_secs(20);
const PAGE: isize = 20;

const EXPLORER_WIDTH: f32 = 210.0;
const DETAIL_WIDTH: f32 = 500.0;
const MIN_PANE_WIDTH: f32 = 150.0;

pub enum Connection {
    Connecting,
    Ready(Cluster),
    Failed(SharedString),
}

/// What the table lists.
#[derive(Clone)]
struct View {
    resource: Resource,
    query: ListQuery,
    /// The object this view was opened from, such as `deployments/web`.
    origin: Option<SharedString>,
}

/// A view to go back to, with the row and filter the user left it at.
struct HistoryEntry {
    view: View,
    filter: String,
    selected: Option<RowKey>,
}

#[derive(Clone, PartialEq)]
struct RowKey {
    namespace: Option<String>,
    name: String,
}

impl RowKey {
    fn of(row: &Row) -> Self {
        Self {
            namespace: row.namespace.clone(),
            name: row.name.clone(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pane {
    Explorer,
    Table,
    Detail,
}

#[derive(Clone, Copy)]
enum Divider {
    Explorer,
    Detail,
}

/// Carried while a divider is dragged.
struct DividerDrag {
    session: EntityId,
    divider: Divider,
}

pub struct Session {
    focus_handle: FocusHandle,
    context: String,
    connection: Connection,
    resources: Vec<Resource>,

    view: View,
    history: Vec<HistoryEntry>,
    table: Table,
    /// Positions in `table.rows` that pass the filter.
    visible: Vec<usize>,
    column_widths: Vec<f32>,
    /// Position in `visible`.
    selected: usize,
    selected_key: Option<RowKey>,
    sort: Option<SortOrder>,
    wide: bool,
    loading: bool,
    error: Option<SharedString>,

    filter: Entity<TextInput>,
    detail: Entity<Detail>,
    table_scroll: UniformListScrollHandle,
    pane: Pane,
    /// Position of the explorer's cursor in the catalog.
    explorer_cursor: usize,
    explorer_width: Option<f32>,
    detail_width: Option<f32>,

    /// Whether this is the tab on screen; others do not poll.
    active: bool,
    connecting: Option<Task<()>>,
    listing: Option<Task<()>>,
    opening: Option<Task<()>>,
}

impl Session {
    pub fn new(context: String, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| TextInput::new("Filter rows", cx));
        cx.subscribe(&filter, |this, _, _: &text_input::Changed, cx| {
            this.update_rows(cx);
        })
        .detach();
        let mut session = Self {
            focus_handle: cx.focus_handle(),
            context,
            connection: Connection::Connecting,
            resources: CATALOG.iter().map(|entry| entry.resource()).collect(),
            view: View {
                resource: CATALOG[0].resource(),
                query: ListQuery::default(),
                origin: None,
            },
            history: Vec::new(),
            table: Table::default(),
            visible: Vec::new(),
            column_widths: Vec::new(),
            selected: 0,
            selected_key: None,
            sort: None,
            wide: false,
            loading: true,
            error: None,
            filter,
            detail: cx.new(|_| Detail::new()),
            table_scroll: UniformListScrollHandle::new(),
            pane: Pane::Table,
            explorer_cursor: 0,
            explorer_width: Some(EXPLORER_WIDTH),
            detail_width: Some(DETAIL_WIDTH),
            active: false,
            connecting: None,
            listing: None,
            opening: None,
        };
        session.connect(cx);
        session
    }

    pub fn context(&self) -> &str {
        &self.context
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn cluster(&self) -> Option<&Cluster> {
        match &self.connection {
            Connection::Ready(cluster) => Some(cluster),
            _ => None,
        }
    }

    pub fn resources(&self) -> &[Resource] {
        &self.resources
    }

    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active != active {
            self.active = active;
            self.reload(cx);
        }
    }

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
                namespace: namespace.or_else(|| self.view.query.namespace.clone()),
                ..Default::default()
            },
            origin: None,
        };
        self.navigate(view, cx);
    }

    /// Switches namespace; `None` shows all of them.
    pub fn set_namespace(&mut self, namespace: Option<String>, cx: &mut Context<Self>) {
        let mut view = self.view.clone();
        view.query = ListQuery {
            namespace,
            ..Default::default()
        };
        view.origin = None;
        // Choosing a namespace while looking at cluster-wide resources means "show me what is in
        // it", so fall back to pods.
        if !view.resource.namespaced {
            view.resource = CATALOG[0].resource();
        }
        self.navigate(view, cx);
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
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
                this.view.query.namespace = Some(cluster.default_namespace().to_string());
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

    fn navigate(&mut self, view: View, cx: &mut Context<Self>) {
        let previous = std::mem::replace(&mut self.view, view);
        self.history.push(HistoryEntry {
            view: previous,
            filter: self.filter.read(cx).text().to_string(),
            selected: self.selected_key.take(),
        });
        self.filter.update(cx, |filter, cx| filter.set_text("", cx));
        self.reset_table(cx);
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.history.pop() else {
            return;
        };
        self.view = entry.view;
        self.selected_key = entry.selected;
        self.filter
            .update(cx, |filter, cx| filter.set_text(entry.filter, cx));
        self.reset_table(cx);
    }

    fn reset_table(&mut self, cx: &mut Context<Self>) {
        self.table = Table::default();
        self.visible.clear();
        self.column_widths.clear();
        self.selected = 0;
        self.sort = None;
        self.error = None;
        self.loading = true;
        self.opening = None;
        self.pane = Pane::Table;
        if let Some(cursor) = CATALOG.iter().position(|entry| {
            entry.resource().qualified_name() == self.view.resource.qualified_name()
        }) {
            self.explorer_cursor = cursor;
        }
        self.detail.update(cx, Detail::clear);
        self.reload(cx);
    }

    /// Lists the current view now, and again at intervals while the tab is on screen.
    fn reload(&mut self, cx: &mut Context<Self>) {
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
                let result = k8s::spawn(async move { cluster.list(&resource, &query).await }).await;
                let interval = if result.is_ok() {
                    REFRESH_INTERVAL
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

    fn set_table(&mut self, result: anyhow::Result<Table>, cx: &mut Context<Self>) {
        self.loading = false;
        match result {
            Ok(table) => {
                self.error = None;
                self.table = table;
                self.column_widths = column_widths(&self.table);
                self.table.sort(self.sort.as_ref());
                self.update_rows(cx);
            }
            // Keep showing the last rows, with the error above them.
            Err(error) => self.error = Some(format!("{error:#}").into()),
        }
        cx.notify();
    }

    /// Reapplies the filter and finds the selected object again.
    fn update_rows(&mut self, cx: &mut Context<Self>) {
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

    fn select(&mut self, position: usize, cx: &mut Context<Self>) {
        self.selected = position.min(self.visible.len().saturating_sub(1));
        self.selected_key = self.selected_row().map(RowKey::of);
        self.table_scroll
            .scroll_to_item(self.selected, ScrollStrategy::Center);
        self.update_detail(cx);
        cx.notify();
    }

    fn selected_row(&self) -> Option<&Row> {
        self.table.rows.get(*self.visible.get(self.selected)?)
    }

    fn selected_object(&self) -> Option<ObjectRef> {
        let row = self.selected_row()?;
        Some(ObjectRef {
            resource: self.view.resource.clone(),
            namespace: row.namespace.clone(),
            name: row.name.clone(),
        })
    }

    fn update_detail(&mut self, cx: &mut Context<Self>) {
        let target = self.cluster().cloned().zip(self.selected_object());
        self.detail.update(cx, |detail, cx| match target {
            Some((cluster, object)) => detail.show_object(cluster, object, cx),
            None => detail.clear(cx),
        });
    }

    /// Opens what is inside the selected object, the way k9s does on enter.
    fn open_selected(&mut self, cx: &mut Context<Self>) {
        let (Some(object), Some(cluster)) = (self.selected_object(), self.cluster().cloned())
        else {
            return;
        };
        let origin = format!("{}/{}", object.resource.plural, object.name);
        let pods = move |query| View {
            resource: CATALOG[0].resource(),
            query,
            origin: Some(origin.into()),
        };
        match object.resource.qualified_name().as_str() {
            "namespaces" => self.set_namespace(Some(object.name), cx),
            "nodes" => {
                let query = ListQuery {
                    field_selector: Some(format!("spec.nodeName={}", object.name)),
                    ..Default::default()
                };
                self.navigate(pods(query), cx);
            }
            _ if object.resource.selects_pods() => {
                self.opening = Some(cx.spawn(async move |this, cx| {
                    let namespace = object.namespace.clone();
                    let selector =
                        k8s::spawn(async move { cluster.pod_selector(&object).await }).await;
                    this.update(cx, |this, cx| match selector {
                        Ok(selector) => {
                            let query = ListQuery {
                                namespace,
                                label_selector: Some(selector),
                                field_selector: None,
                            };
                            this.navigate(pods(query), cx);
                        }
                        Err(error) => {
                            this.error = Some(format!("{error:#}").into());
                            cx.notify();
                        }
                    })
                    .ok();
                }));
            }
            _ => self.focus_pane(Pane::Detail, cx),
        }
    }

    fn focus_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        match pane {
            Pane::Explorer if self.explorer_width.is_none() => {
                self.explorer_width = Some(EXPLORER_WIDTH);
            }
            Pane::Detail if self.detail_width.is_none() => self.detail_width = Some(DETAIL_WIDTH),
            _ => {}
        }
        self.pane = pane;
        cx.notify();
    }

    fn cycle_pane(&mut self, step: usize, cx: &mut Context<Self>) {
        let panes: Vec<_> = [
            (Pane::Explorer, self.explorer_width.is_some()),
            (Pane::Table, true),
            (Pane::Detail, self.detail_width.is_some()),
        ]
        .into_iter()
        .filter_map(|(pane, shown)| shown.then_some(pane))
        .collect();
        let current = panes.iter().position(|&pane| pane == self.pane);
        let next = (current.unwrap_or_default() + step) % panes.len();
        self.focus_pane(panes[next], cx);
    }

    /// Moves the cursor of the focused pane.
    fn move_by(&mut self, rows: isize, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Explorer => {
                let cursor = self.explorer_cursor.saturating_add_signed(rows);
                self.explorer_cursor = cursor.min(CATALOG.len() - 1);
            }
            Pane::Table => self.select(self.selected.saturating_add_signed(rows), cx),
            Pane::Detail => self.detail.read(cx).scroll_by(rows),
        }
        cx.notify();
    }

    fn move_to(&mut self, row: usize, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Explorer => self.explorer_cursor = row.min(CATALOG.len() - 1),
            Pane::Table => self.select(row, cx),
            Pane::Detail => self.detail.read(cx).scroll_to(row),
        }
        cx.notify();
    }

    fn sort_by(&mut self, column: &str, cx: &mut Context<Self>) {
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

    fn reverse_sort(&mut self, cx: &mut Context<Self>) {
        let sort = self.sort.get_or_insert_with(|| SortOrder {
            column: "NAME".into(),
            descending: false,
        });
        sort.descending = !sort.descending;
        self.apply_sort(cx);
    }

    fn apply_sort(&mut self, cx: &mut Context<Self>) {
        self.table.sort(self.sort.as_ref());
        self.update_rows(cx);
    }

    fn show_detail(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.detail_width.get_or_insert(DETAIL_WIDTH);
        self.detail
            .update(cx, |detail, cx| detail.set_mode(mode, cx));
        cx.notify();
    }

    fn is_filtering(&self, window: &Window, cx: &App) -> bool {
        self.filter.focus_handle(cx).is_focused(window)
    }

    fn start_filter(&mut self, _: &StartFilter, window: &mut Window, cx: &mut Context<Self>) {
        self.pane = Pane::Table;
        window.focus(&self.filter.focus_handle(cx), cx);
        cx.notify();
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_filtering(window, cx) {
            window.focus(&self.focus_handle, cx);
            return;
        }
        match self.pane {
            Pane::Explorer => {
                self.open_resource(CATALOG[self.explorer_cursor].resource(), None, cx);
            }
            Pane::Table => self.open_selected(cx),
            Pane::Detail => {}
        }
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        let filtering = self.is_filtering(window, cx);
        window.focus(&self.focus_handle, cx);
        if filtering || !self.filter.read(cx).text().is_empty() {
            self.filter.update(cx, |filter, cx| filter.set_text("", cx));
        } else if self.pane == Pane::Table {
            self.go_back(cx);
        } else {
            self.focus_pane(Pane::Table, cx);
        }
    }

    fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.connection, Connection::Failed(_)) {
            self.connect(cx);
        } else {
            self.reload(cx);
            self.detail.update(cx, Detail::reload);
        }
    }

    fn open_catalog_entry(
        &mut self,
        entry: &OpenCatalogEntry,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_resource(CATALOG[entry.0].resource(), None, cx);
    }

    fn copy_name(&mut self, _: &CopyName, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.selected_row() {
            cx.write_to_clipboard(ClipboardItem::new_string(row.name.clone()));
        }
    }

    fn copy_detail(&mut self, _: &CopyDetail, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.detail.read(cx).text() {
            let item = ClipboardItem::new_string(text.to_string());
            cx.write_to_clipboard(item);
        }
    }

    fn drag_divider(
        &mut self,
        event: &DragMoveEvent<DividerDrag>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drag = event.drag(cx);
        if drag.session != cx.entity_id() {
            return;
        }
        let x = event.event.position.x;
        let max = event.bounds.size.width * 0.7;
        let clamp = |width: gpui::Pixels| Some(width.clamp(px(MIN_PANE_WIDTH), max).into());
        match drag.divider {
            Divider::Explorer => self.explorer_width = clamp(x - event.bounds.left()),
            Divider::Detail => self.detail_width = clamp(event.bounds.right() - x),
        }
        cx.notify();
    }

    fn render_divider(&self, divider: Divider, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = match divider {
            Divider::Explorer => "explorer-divider",
            Divider::Detail => "detail-divider",
        };
        let drag = DividerDrag {
            session: cx.entity_id(),
            divider,
        };
        div()
            .id(id)
            .flex_none()
            .w(px(4.))
            .h_full()
            .bg(rgb(theme::BORDER))
            .cursor_col_resize()
            .hover(|divider| divider.bg(rgb(theme::ACCENT)))
            .on_drag(drag, |_, _, _, cx| cx.new(|_| Empty))
    }

    fn render_detail(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("detail")
            .flex_none()
            .w(px(width))
            .h_full()
            .bg(rgb(theme::PANEL))
            .border_t_2()
            .border_color(self.pane_color(Pane::Detail))
            .on_click(cx.listener(|this, _, _, cx| this.focus_pane(Pane::Detail, cx)))
            .child(self.detail.clone())
    }

    /// The color of a pane's top edge, which marks the focused one.
    fn pane_color(&self, pane: Pane) -> gpui::Rgba {
        rgb(if pane == self.pane {
            theme::ACCENT
        } else {
            theme::PANEL
        })
    }
}

impl Focusable for Session {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // While typing, plain keys must reach the filter instead of triggering shortcuts.
        let filtering = self.is_filtering(window, cx);
        let panes = div()
            .flex_1()
            .min_h_0()
            .flex()
            .on_drag_move(cx.listener(Self::drag_divider))
            .children(
                self.explorer_width
                    .map(|width| self.render_explorer(width, cx)),
            )
            .children(
                self.explorer_width
                    .map(|_| self.render_divider(Divider::Explorer, cx)),
            )
            .child(self.render_table(filtering, cx))
            .children(
                self.detail_width
                    .map(|_| self.render_divider(Divider::Detail, cx)),
            )
            .children(self.detail_width.map(|width| self.render_detail(width, cx)));

        div()
            .track_focus(&self.focus_handle)
            .when(!filtering, |session| session.key_context(SESSION_CONTEXT))
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(Self::start_filter))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::refresh))
            .on_action(cx.listener(Self::open_catalog_entry))
            .on_action(cx.listener(Self::copy_name))
            .on_action(cx.listener(Self::copy_detail))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_by(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.move_by(-1, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.move_by(PAGE, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.move_by(-PAGE, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.move_to(0, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| this.move_to(usize::MAX, cx)))
            .on_action(cx.listener(|this, _: &FocusNextPane, _, cx| this.cycle_pane(1, cx)))
            .on_action(cx.listener(|this, _: &FocusPreviousPane, _, cx| this.cycle_pane(2, cx)))
            .on_action(cx.listener(|this, _: &AllNamespaces, _, cx| this.set_namespace(None, cx)))
            .on_action(cx.listener(|this, _: &ShowDescribe, _, cx| {
                this.show_detail(Mode::Describe, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowYaml, _, cx| this.show_detail(Mode::Yaml, cx)))
            .on_action(cx.listener(|this, _: &ShowLogs, _, cx| this.show_detail(Mode::Logs, cx)))
            .on_action(cx.listener(|this, _: &SortByName, _, cx| this.sort_by("NAME", cx)))
            .on_action(cx.listener(|this, _: &SortByAge, _, cx| this.sort_by("AGE", cx)))
            .on_action(cx.listener(|this, _: &SortByStatus, _, cx| this.sort_by("STATUS", cx)))
            .on_action(cx.listener(|this, _: &ReverseSort, _, cx| this.reverse_sort(cx)))
            .on_action(cx.listener(|this, _: &ToggleWide, _, cx| {
                this.wide = !this.wide;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleExplorer, _, cx| {
                this.explorer_width = this.explorer_width.xor(Some(EXPLORER_WIDTH));
                this.focus_pane(Pane::Table, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleDetail, _, cx| {
                this.detail_width = this.detail_width.xor(Some(DETAIL_WIDTH));
                this.focus_pane(Pane::Table, cx);
            }))
            .child(self.render_header())
            .child(panes)
            .child(Self::render_hints())
    }
}
