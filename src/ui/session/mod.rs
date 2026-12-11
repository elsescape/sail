//! One tab: a connection to a cluster and what is being looked at.

mod actions;
mod changes;
mod data;
mod explorer;
mod header;
mod hints;
mod navigation;
mod panes;
mod rows;
mod table;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, SharedString, Task, UniformListScrollHandle,
    Window, deferred, div, prelude::*,
};

use self::{
    changes::{Notice, Question},
    navigation::{HistoryEntry, View},
    panes::{Divider, Pane, panes_size},
    rows::RowKey,
};
use super::{
    commands::*,
    components::text_input::{self, TextInput},
    detail::{Detail, Mode},
    logs::Logs,
};
use crate::k8s::{CATALOG, Change, Cluster, ListQuery, Resource, SortOrder, Table};
use crate::settings;

const PAGE: isize = 20;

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
    /// Whether to show logs of resources that have them.
    logs_shown: bool,
    logs_zoomed: bool,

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
            logs_shown: false,
            logs_zoomed: false,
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
            None => self.focus_handle.clone(),
        }
    }
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // While typing, plain keys must reach the filter instead of triggering shortcuts.
        let filtering = self.is_filtering(window, cx);
        let layout = settings::layout(cx);
        let layout = Self::fit(layout, panes_size(window, layout.zoom));
        let zoomed = self.has_zoomed_logs();
        let panes = div()
            .flex_1()
            .min_h_0()
            .flex()
            .on_drag_move(cx.listener(Self::drag_divider))
            .map(|panes| {
                if zoomed {
                    panes
                } else if layout.left_collapsed {
                    panes.child(self.render_explorer_strip(cx))
                } else {
                    panes
                        .child(self.render_explorer(layout.left_width, cx))
                        .child(self.render_divider(Divider::Explorer, cx))
                }
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .when(!zoomed, |column| {
                        column.child(self.render_table(filtering, cx))
                    })
                    .when(self.has_collapsed_logs(), |column| {
                        column.child(self.render_collapsed_logs(cx))
                    })
                    .when(self.has_logs_pane() && !zoomed, |column| {
                        column
                            .child(self.render_divider(Divider::Logs, cx))
                            .child(self.render_logs(Some(layout.logs_height), cx))
                    })
                    .when(zoomed, |column| column.child(self.render_logs(None, cx))),
            )
            .map(|panes| {
                if zoomed {
                    panes
                } else if layout.right_collapsed {
                    panes.child(self.render_detail_strip(cx))
                } else {
                    panes
                        .child(self.render_divider(Divider::Detail, cx))
                        .child(self.render_detail(layout.right_width, cx))
                }
            });

        div()
            .track_focus(&self.focus_handle)
            .when(!filtering && self.question.is_none(), |session| {
                session.key_context(SESSION_CONTEXT)
            })
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(Self::start_filter))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::refresh))
            .on_action(cx.listener(Self::open_catalog_entry))
            .on_action(cx.listener(Self::copy_selection))
            .on_action(cx.listener(Self::copy_name))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy_detail))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_by(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.move_by(-1, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.move_by(PAGE, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.move_by(-PAGE, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.move_to(0, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| this.move_to(usize::MAX, cx)))
            .on_action(cx.listener(|this, _: &AllNamespaces, _, cx| this.set_namespace(None, cx)))
            .on_action(cx.listener(|this, _: &ShowDescribe, _, cx| {
                this.show_detail(Mode::Describe, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowYaml, _, cx| this.show_detail(Mode::Yaml, cx)))
            .on_action(cx.listener(|this, _: &ShowDecoded, _, cx| {
                this.show_detail(Mode::Decoded, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleLogs, _, cx| this.toggle_logs(cx)))
            .on_action(cx.listener(|this, _: &ZoomLogs, _, cx| this.toggle_zoomed_logs(cx)))
            .on_action(cx.listener(|this, _: &Delete, window, cx| {
                this.ask_to_change(Change::Delete, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Kill, window, cx| {
                this.ask_to_change(Change::Kill, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Restart, window, cx| {
                this.ask_to_change(Change::Restart, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Scale, window, cx| {
                this.ask_to_change(Change::Scale(0), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SortByName, _, cx| this.sort_by("NAME", cx)))
            .on_action(cx.listener(|this, _: &SortByAge, _, cx| this.sort_by("AGE", cx)))
            .on_action(cx.listener(|this, _: &SortByStatus, _, cx| this.sort_by("STATUS", cx)))
            .on_action(cx.listener(|this, _: &ReverseSort, _, cx| this.reverse_sort(cx)))
            .on_action(cx.listener(|this, _: &ToggleWide, _, cx| {
                this.wide = !this.wide;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleExplorer, _, cx| {
                let mut layout = settings::layout(cx);
                layout.left_collapsed = !layout.left_collapsed;
                settings::set_layout(layout, cx);
                this.focus_pane(Pane::Table, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleDetail, _, cx| {
                let mut layout = settings::layout(cx);
                layout.right_collapsed = !layout.right_collapsed;
                settings::set_layout(layout, cx);
                this.focus_pane(Pane::Table, cx);
            }))
            .child(self.render_header())
            .child(panes)
            .child(self.render_hints(cx))
            .children(
                self.question
                    .as_ref()
                    .map(|question| deferred(question.dialog.clone()).with_priority(1)),
            )
    }
}
