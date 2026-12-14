//! What the keyboard shortcuts do.

use gpui::{App, ClipboardItem, Context, Div, Entity, Focusable, InteractiveElement, Window};

use super::{Connection, Pane, Session};
use crate::{
    k8s::{CATALOG, Change, LogRange},
    settings,
    ui::{
        commands::*,
        detail::{Detail, Mode},
        logs::Logs,
        manifest::{self, Manifest},
        text_view::TextView,
    },
};

const PAGE: isize = 20;

impl Session {
    /// Makes `root` respond to everything that can be done in a session.
    pub(super) fn register_actions(root: Div, cx: &mut Context<Self>) -> Div {
        let root = Self::register_text_actions(root, cx);
        root.on_action(cx.listener(Self::start_filter))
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
            .on_action(cx.listener(|this, _: &ShowEvents, _, cx| {
                this.show_detail(Mode::Events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleYaml, window, cx| {
                this.toggle_manifest(manifest::Mode::Yaml, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleDecoded, window, cx| {
                this.toggle_manifest(manifest::Mode::Decoded, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleLogs, _, cx| this.toggle_logs(false, cx)))
            .on_action(cx.listener(|this, _: &TogglePreviousLogs, _, cx| {
                this.toggle_logs(true, cx);
            }))
            .on_action(cx.listener(|this, range: &ShowLogRange, _, cx| {
                this.change_logs(|options| options.range = LogRange::ALL[range.0], cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTimestamps, _, cx| {
                this.change_logs(|options| options.timestamps = !options.timestamps, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleWrap, _, cx| {
                let text = this.logs.read(cx).text().clone();
                text.update(cx, TextView::toggle_wrap);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ShowForwards, _, cx| this.show_forwards(cx)))
            .on_action(cx.listener(|this, _: &ToggleFaults, _, cx| {
                this.faults_only = !this.faults_only;
                this.update_rows(cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousView, _, cx| this.go_back(cx)))
            .on_action(cx.listener(|this, _: &NextView, _, cx| this.go_forward(cx)))
            .on_action(cx.listener(|this, _: &LastView, _, cx| this.go_to_last_view(cx)))
            .on_action(cx.listener(|this, _: &JumpToOwner, _, cx| this.jump_to_owner(cx)))
            .on_action(cx.listener(|this, _: &ShowNode, _, cx| this.show_node(cx)))
            .on_action(cx.listener(|this, _: &ShowReplicaSets, _, cx| {
                this.show_replica_sets(cx);
            }))
            .on_action(cx.listener(|this, _: &WarpToNamespace, _, cx| {
                this.warp_to_namespace(cx);
            }))
            .on_action(cx.listener(|this, _: &UseNamespace, _, cx| this.use_namespace(cx)))
            .on_action(cx.listener(|this, _: &ToggleReadOnly, window, cx| {
                this.toggle_read_only(window, cx);
            }))
            .on_action(
                cx.listener(|this, favorite: &OpenFavoriteNamespace, _, cx| {
                    this.open_favorite_namespace(favorite.0, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &CopyNamespace, _, cx| this.copy_namespace(cx)))
            .on_action(cx.listener(|this, _: &Attach, window, cx| this.attach(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomPane, window, cx| {
                this.toggle_zoomed_pane(window, cx);
            }))
            .on_action(cx.listener(Self::open_shell))
            .on_action(cx.listener(|this, _: &OpenTerminal, window, cx| {
                this.open_local_terminal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchToShell, window, cx| {
                this.switch_to_shell(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ForwardPort, window, cx| {
                this.forward_selected(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Delete, window, cx| {
                this.ask_to_change(Change::Delete, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Kill, window, cx| {
                this.ask_to_change(Change::Kill, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Restart, window, cx| {
                this.ask_to_change(Change::Restart, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Rollback, window, cx| {
                this.ask_to_change(Change::Rollback(0), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SyncApp, window, cx| {
                this.ask_to_change(Change::Sync, window, cx);
            }))
            .on_action(cx.listener(|this, _: &RefreshApp, window, cx| {
                this.ask_to_change(Change::Refresh { hard: false }, window, cx);
            }))
            .on_action(cx.listener(|this, _: &HardRefreshApp, window, cx| {
                this.ask_to_change(Change::Refresh { hard: true }, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Scale, window, cx| {
                this.ask_to_change(Change::Scale(0), window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cordon, window, cx| {
                this.ask_to_change(Change::Cordon, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Uncordon, window, cx| {
                this.ask_to_change(Change::Uncordon, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Drain, window, cx| {
                this.ask_to_change(Change::Drain, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Trigger, window, cx| {
                this.ask_to_change(Change::Trigger, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Suspend, window, cx| {
                this.ask_to_change(Change::Suspend(!this.is_suspended()), window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleMark, _, cx| this.toggle_mark(cx)))
            .on_action(cx.listener(|this, _: &MarkRange, _, cx| this.mark_range(cx)))
            .on_action(cx.listener(|this, _: &ClearMarks, _, cx| this.clear_marks(cx)))
            .on_action(cx.listener(|this, _: &SortByCpu, _, cx| this.sort_by("CPU", cx)))
            .on_action(cx.listener(|this, _: &SortByMemory, _, cx| this.sort_by("MEM", cx)))
            .on_action(cx.listener(|this, _: &SortByName, _, cx| this.sort_by("NAME", cx)))
            .on_action(cx.listener(|this, _: &SortByAge, _, cx| this.sort_by("AGE", cx)))
            .on_action(cx.listener(|this, _: &SortByStatus, _, cx| this.sort_by("STATUS", cx)))
            .on_action(cx.listener(|this, _: &SortByNamespace, _, cx| {
                this.sort_by("NAMESPACE", cx);
            }))
            .on_action(cx.listener(|this, _: &SortByReady, _, cx| this.sort_by("READY", cx)))
            .on_action(cx.listener(|this, _: &SortByRestarts, _, cx| {
                this.sort_by("RESTARTS", cx);
            }))
            .on_action(cx.listener(|this, _: &SortByIp, _, cx| this.sort_by("IP", cx)))
            .on_action(cx.listener(|this, _: &ReverseSort, _, cx| this.reverse_sort(cx)))
            .on_action(cx.listener(|this, _: &ToggleWide, _, cx| {
                this.wide = !this.wide;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleExplorer, _, cx| {
                settings::update_layout(cx, |layout| {
                    layout.left_collapsed = !layout.left_collapsed;
                });
                this.focus_pane(Pane::Table, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleDetail, _, cx| this.toggle_detail(cx)))
            .on_action(cx.listener(|this, _: &ToggleBottom, window, cx| {
                this.toggle_bottom(window, cx);
            }))
    }

    pub(super) fn is_filtering(&self, window: &Window, cx: &App) -> bool {
        self.filter.focus_handle(cx).is_focused(window)
    }

    pub(super) fn start_filter(
        &mut self,
        _: &StartFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pane != Pane::Table {
            // Rows are not what the user is looking at.
            self.find(window, cx);
            return;
        }
        window.focus(&self.filter.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_filtering(window, cx) {
            window.focus(&self.focus_handle, cx);
            return;
        }
        match self.pane {
            Pane::Table => self.open_selected(cx),
            Pane::Bottom | Pane::Detail => {}
        }
    }

    pub(super) fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_search(window, cx) {
            return;
        }
        if self.is_editing(window, cx) {
            self.cancel_edit(window, cx);
            return;
        }
        let filtering = self.is_filtering(window, cx);
        window.focus(&self.focus_handle, cx);
        for text in self.texts(cx) {
            text.update(cx, TextView::clear_selection);
        }
        if !filtering && self.pane != Pane::Table {
            self.focus_pane(Pane::Table, cx);
        } else if filtering || !self.filter.read(cx).text().is_empty() {
            self.filter.update(cx, |filter, cx| filter.set_text("", cx));
        } else if !self.marked.is_empty() {
            self.clear_marks(cx);
        } else {
            self.go_back(cx);
        }
    }

    pub(super) fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.connection, Connection::Failed(_)) {
            self.connect(cx);
        } else {
            self.reload(cx);
            self.detail.update(cx, Detail::reload);
            self.logs.update(cx, Logs::reload);
            self.manifest.update(cx, Manifest::reload);
        }
    }

    pub(super) fn open_catalog_entry(
        &mut self,
        entry: &OpenCatalogEntry,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_resource(CATALOG[entry.0].resource(), None, cx);
    }

    /// The blocks of text on screen, starting with the focused one.
    pub(super) fn texts(&self, cx: &App) -> Vec<Entity<TextView>> {
        let detail = self.detail.read(cx);
        let detail = (detail.mode() == Mode::Describe).then(|| detail.text().clone());
        let bottom = self.bottom_text(cx);
        let texts = if self.pane == Pane::Bottom {
            [bottom, detail]
        } else {
            [detail, bottom]
        };
        texts.into_iter().flatten().collect()
    }

    /// The text to act on: what the bottom pane shows if it is focused, or else the description.
    pub(super) fn focus_text(&mut self, cx: &mut Context<Self>) -> Entity<TextView> {
        if let Some(text) = self.bottom_text(cx).filter(|_| self.pane == Pane::Bottom) {
            return text;
        }
        self.focus_pane(Pane::Detail, cx);
        self.show_detail(Mode::Describe, cx);
        self.detail.read(cx).text().clone()
    }

    /// Selects all text in the focused pane.
    pub(super) fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.focus_text(cx);
        text.update(cx, TextView::select_all);
    }

    pub(super) fn copy_selection(
        &mut self,
        _: &CopySelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self
            .texts(cx)
            .into_iter()
            .find_map(|text| text.read(cx).selected_text());
        match selected {
            Some(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            None => self.copy_name(&CopyName, window, cx),
        }
    }

    pub(super) fn copy_name(&mut self, _: &CopyName, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.selected_row() {
            cx.write_to_clipboard(ClipboardItem::new_string(row.name.clone()));
        }
    }

    fn copy_namespace(&mut self, cx: &mut Context<Self>) {
        let namespace = self.selected_object().and_then(|object| object.namespace);
        if let Some(namespace) = namespace {
            cx.write_to_clipboard(ClipboardItem::new_string(namespace));
        }
    }

    pub(super) fn copy_detail(&mut self, _: &CopyDetail, _: &mut Window, cx: &mut Context<Self>) {
        let bottom = self.bottom_text(cx).filter(|_| self.pane == Pane::Bottom);
        let detail = self.detail.read(cx);
        match bottom {
            Some(text) => text.update(cx, TextView::copy_all),
            None if detail.mode() == Mode::Events => {
                self.detail.update(cx, |detail, cx| detail.copy_events(cx));
            }
            None => detail.text().clone().update(cx, TextView::copy_all),
        }
    }
}
