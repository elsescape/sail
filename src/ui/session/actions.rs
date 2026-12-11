//! What the keyboard shortcuts do.

use gpui::{App, ClipboardItem, Context, Entity, Focusable, Window};

use super::{Connection, Pane, Session};
use crate::{
    k8s::CATALOG,
    ui::{commands::*, detail::Detail, logs::Logs, text_view::TextView},
};

impl Session {
    pub(super) fn is_filtering(&self, window: &Window, cx: &App) -> bool {
        self.filter.focus_handle(cx).is_focused(window)
    }

    pub(super) fn start_filter(
        &mut self,
        _: &StartFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pane = Pane::Table;
        window.focus(&self.filter.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_filtering(window, cx) {
            window.focus(&self.focus_handle, cx);
            return;
        }
        match self.pane {
            Pane::Explorer => {
                self.open_resource(CATALOG[self.explorer_cursor].resource(), None, cx);
            }
            Pane::Table => self.open_selected(cx),
            Pane::Logs | Pane::Detail => {}
        }
    }

    pub(super) fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        let filtering = self.is_filtering(window, cx);
        window.focus(&self.focus_handle, cx);
        for text in self.texts(cx) {
            text.update(cx, TextView::clear_selection);
        }
        if filtering || !self.filter.read(cx).text().is_empty() {
            self.filter.update(cx, |filter, cx| filter.set_text("", cx));
        } else if self.pane == Pane::Table {
            self.go_back(cx);
        } else {
            self.focus_pane(Pane::Table, cx);
        }
    }

    pub(super) fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.connection, Connection::Failed(_)) {
            self.connect(cx);
        } else {
            self.reload(cx);
            self.detail.update(cx, Detail::reload);
            self.logs.update(cx, Logs::reload);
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
    fn texts(&self, cx: &App) -> Vec<Entity<TextView>> {
        let detail = self.detail.read(cx).text().clone();
        let logs = self.logs.read(cx).text().clone();
        if !self.has_logs_pane() {
            vec![detail]
        } else if self.pane == Pane::Logs {
            vec![logs, detail]
        } else {
            vec![detail, logs]
        }
    }

    /// Selects all logs if they are focused, or else all details.
    pub(super) fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.pane != Pane::Logs {
            self.focus_pane(Pane::Detail, cx);
        }
        if let Some(text) = self.texts(cx).first() {
            text.update(cx, TextView::select_all);
        }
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

    pub(super) fn copy_detail(&mut self, _: &CopyDetail, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.detail.read(cx).text().clone();
        text.update(cx, TextView::copy_all);
    }
}
