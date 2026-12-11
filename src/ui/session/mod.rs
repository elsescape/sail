//! One tab: a connection to a cluster and what is being looked at.

mod actions;
mod bottom;
mod bottom_bar;
mod changes;
mod data;
mod dividers;
mod explorer;
mod header;
mod hints;
mod navigation;
mod panes;
mod rows;
mod search;
mod shells;
mod table;

use gpui::{
    App, Context, Entity, EntityId, FocusHandle, Focusable, SharedString, Task,
    UniformListScrollHandle, Window, deferred, div, prelude::*,
};

use self::{
    bottom::BottomSize,
    changes::{Notice, Question},
    navigation::{HistoryEntry, View},
    panes::Pane,
    rows::RowKey,
    shells::Shell,
};
use super::{
    commands::*,
    components::text_input::{self, TextInput},
    detail::Detail,
    logs::Logs,
};
use crate::k8s::{CATALOG, Cluster, ListQuery, Resource, SortOrder, Table};

pub enum Connection {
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
    question: Option<Question>,
    notice: Option<Notice>,

    filter: Entity<TextInput>,
    detail: Entity<Detail>,
    logs: Entity<Logs>,
    table_scroll: UniformListScrollHandle,
    pane: Pane,
    bottom_size: BottomSize,
    shells: Vec<Shell>,
    /// The shell that the bottom pane shows, or else it shows the logs.
    shell: Option<EntityId>,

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
            question: None,
            notice: None,
            filter,
            detail: cx.new(Detail::new),
            logs: cx.new(Logs::new),
            table_scroll: UniformListScrollHandle::new(),
            pane: Pane::Table,
            bottom_size: BottomSize::Collapsed,
            shells: Vec::new(),
            shell: None,
            active: false,
            connecting: None,
            listing: None,
            opening: None,
        };
        // Work on other threads would make tests unpredictable.
        if !cfg!(test) {
            session.connect(cx);
        }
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
}

impl Focusable for Session {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.question {
            Some(question) => question.dialog.focus_handle(cx),
            None => self
                .focused_shell(cx)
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
            || self.searched_text(window, cx).is_some();
        let root = div()
            .track_focus(&self.focus_handle)
            .when(!typing, |session| session.key_context(SESSION_CONTEXT))
            .relative()
            .size_full()
            .flex()
            .flex_col();
        Self::register_actions(root, cx)
            .child(self.render_header())
            .child(self.render_panes(filtering, window, cx))
            .child(self.render_hints(window, cx))
            .children(
                self.question
                    .as_ref()
                    .map(|question| deferred(question.dialog.clone()).with_priority(1)),
            )
    }
}
