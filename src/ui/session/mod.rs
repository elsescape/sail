//! One tab: a connection to a cluster and what is being looked at.

mod access;
mod actions;
mod bottom;
mod bottom_bar;
mod changes;
mod closing;
mod data;
mod dividers;
mod edit;
mod explorer;
mod forwards;
mod header;
mod hints;
mod jump;
mod marks;
mod menu;
mod navigation;
mod panes;
mod rows;
mod search;
mod shells;
mod table;

#[cfg(test)]
pub(crate) use access::is_read_only;
pub(crate) use access::set_read_only;

pub use self::{closing::CloseConfirmed, hints::Hint};

use std::collections::HashSet;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, SharedString, Task, UniformListScrollHandle,
    Window, deferred, div, prelude::*,
};

use self::{
    bottom::{BottomSize, BottomState, BottomTab},
    changes::{Notice, Question},
    forwards::Forwards,
    navigation::{HistoryEntry, View},
    panes::Pane,
    rows::RowKey,
    shells::Shell,
};
use super::{
    components::text_input::{self, TextInput},
    detail::{Detail, ToggleZoom},
    logs::Logs,
    manifest::Manifest,
};
use crate::k8s::{self, CATALOG, Cluster, ListQuery, Resource, SortOrder, Table};
use crate::settings::{self, SavedTab, SavedView};

pub enum Connection {
    /// Not before the tab is on screen.
    Idle,
    Connecting,
    Ready(Cluster),
    Failed(SharedString),
}

pub struct Session {
    focus_handle: FocusHandle,
    context: String,
    connection: Connection,
    resources: Vec<Resource>,

    view: View,
    history: Vec<HistoryEntry>,
    /// Whether the namespace is not just a guess any more.
    has_namespace: bool,
    /// Views that the user went back from, the next one last.
    future: Vec<HistoryEntry>,
    /// Namespaces that were used before, each with a key of its own.
    favorites: Vec<String>,
    table: Table,
    /// Positions in `table.rows` that pass the filter.
    visible: Vec<usize>,
    column_widths: Vec<f32>,
    /// Position in `visible`.
    selected: usize,
    selected_key: Option<RowKey>,
    /// The rows that the next change applies to.
    marked: HashSet<RowKey>,
    /// The row that was marked last.
    last_marked: Option<RowKey>,
    sort: Option<SortOrder>,
    /// The label selector that the filter asks the server for, once it is applied.
    labels: Option<String>,
    wide: bool,
    /// Whether to list only what is in trouble.
    faults_only: bool,
    loading: bool,
    error: Option<SharedString>,
    question: Option<Question>,
    notice: Option<Notice>,

    filter: Entity<TextInput>,
    detail: Entity<Detail>,
    logs: Entity<Logs>,
    manifest: Entity<Manifest>,
    table_scroll: UniformListScrollHandle,
    pane: Pane,
    bottom_size: BottomSize,
    /// Whether the bottom pane was opened for a while, to collapse again once it loses focus.
    peeking_bottom: bool,
    /// Whether the details are shown, though collapsed, until they lose focus.
    peeking_detail: bool,
    /// The table or the details, if either fills the window; the bottom pane has its own size.
    zoomed: Option<Pane>,
    shells: Vec<Shell>,
    forwards: Forwards,
    /// What the bottom pane shows, if that makes sense for what is selected.
    preferred_tab: BottomTab,
    /// What the bottom pane was like before editing, to go back to.
    before_edit: Option<BottomState>,

    /// Whether this is the tab on screen; others do not poll.
    active: bool,
    connecting: Option<Task<()>>,
    listing: Option<Task<()>>,
    opening: Option<Task<()>>,
}

impl Session {
    pub fn new(context: String, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| TextInput::new("Filter rows, or -l app=web by labels", cx));
        cx.subscribe(&filter, |this, _, _: &text_input::Changed, cx| {
            this.update_rows(cx);
            this.apply_labels_soon(cx);
        })
        .detach();
        let detail = cx.new(Detail::new);
        cx.subscribe(&detail, |this, _, _: &ToggleZoom, cx| {
            this.focus_pane(Pane::Detail, cx);
            this.toggle_zoomed(Pane::Detail, cx);
        })
        .detach();
        // Nothing is dropped on quitting, which would leave programs running.
        cx.on_app_quit(|_, _| {
            k8s::kill_all();
            async {}
        })
        .detach();
        let mut favorites = settings::namespaces(&context, cx);
        if favorites.is_empty() {
            favorites.push("default".into());
        }
        Self {
            focus_handle: cx.focus_handle(),
            context,
            connection: Connection::Idle,
            resources: CATALOG.iter().map(|entry| entry.resource()).collect(),
            view: View {
                resource: CATALOG[0].resource(),
                query: ListQuery::default(),
                origin: None,
            },
            history: Vec::new(),
            has_namespace: false,
            future: Vec::new(),
            favorites,
            table: Table::default(),
            visible: Vec::new(),
            column_widths: Vec::new(),
            selected: 0,
            selected_key: None,
            marked: HashSet::new(),
            last_marked: None,
            sort: None,
            labels: None,
            wide: false,
            faults_only: false,
            loading: true,
            error: None,
            question: None,
            notice: None,
            filter,
            detail,
            logs: cx.new(Logs::new),
            manifest: cx.new(Manifest::new),
            table_scroll: UniformListScrollHandle::new(),
            pane: Pane::Table,
            bottom_size: BottomSize::Collapsed,
            peeking_bottom: false,
            peeking_detail: false,
            zoomed: None,
            shells: Vec::new(),
            forwards: Forwards::default(),
            preferred_tab: BottomTab::Logs,
            before_edit: None,
            active: false,
            connecting: None,
            listing: None,
            opening: None,
        }
    }

    /// Shows what the tab showed when the app was last open.
    pub fn restore(&mut self, saved: SavedView) {
        self.view.resource = saved.resource;
        self.view.query.namespace = saved.namespace;
        self.has_namespace = true;
    }

    /// What to show when the app is opened again.
    pub fn saved(&self) -> SavedTab {
        let view = self.chosen_view();
        SavedTab {
            context: self.context.clone(),
            view: self.has_namespace.then(|| SavedView {
                resource: view.resource.clone(),
                namespace: view.query.namespace.clone(),
            }),
        }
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
            // Work on other threads would make tests unpredictable.
            if active && matches!(self.connection, Connection::Idle) && !cfg!(test) {
                self.connect(cx);
            }
            self.reload(cx);
            self.detail
                .update(cx, |detail, cx| detail.set_active(active, cx));
        }
    }
}

impl Focusable for Session {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.question {
            Some(question) => question.dialog.focus_handle(cx),
            None => self
                .focused_shell(cx)
                .or_else(|| self.focused_editor(cx))
                .unwrap_or_else(|| self.focus_handle.clone()),
        }
    }
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_focus(window, cx);
        let filtering = self.is_filtering(window, cx);
        // While typing, plain keys must not trigger shortcuts.
        let typing = filtering
            || self.question.is_some()
            || self.typing_in_shell(window, cx)
            || self.searched_text(window, cx).is_some()
            || self.is_editing(window, cx);
        let root = div()
            .track_focus(&self.focus_handle)
            .when(!typing, |session| session.key_context(self.key_context()))
            .relative()
            .size_full()
            .flex()
            .flex_col();
        Self::register_actions(root, cx)
            .child(self.render_header(cx))
            .child(self.render_panes(filtering, window, cx))
            .children(
                self.question
                    .as_ref()
                    .map(|question| deferred(question.dialog.clone()).with_priority(1)),
            )
    }
}
