//! The pane below the table: the logs, or a shell.

use gpui::{Context, Focusable, Window, div, prelude::*, rgb};

use super::{Pane, Session};
use crate::ui::theme;

/// The pane can be a bar of tabs, open, or cover the other panes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BottomSize {
    Collapsed,
    Open,
    Zoomed,
}

#[derive(Clone, Copy)]
pub(super) enum BottomTab {
    Logs,
    /// Position in the shells.
    Shell(usize),
}

impl Session {
    /// What there is to show, whether or not the pane is collapsed.
    pub(super) fn bottom_tab(&self) -> Option<BottomTab> {
        let shell = self.shell.and_then(|id| self.shell_position(id));
        match shell {
            Some(ix) => Some(BottomTab::Shell(ix)),
            None => self.view.resource.has_logs().then_some(BottomTab::Logs),
        }
    }

    /// What is on screen.
    pub(super) fn visible_tab(&self) -> Option<BottomTab> {
        self.bottom_tab()
            .filter(|_| self.bottom_size != BottomSize::Collapsed)
    }

    /// Whether the logs are on screen.
    pub(super) fn has_logs_pane(&self) -> bool {
        matches!(self.visible_tab(), Some(BottomTab::Logs))
    }

    /// Whether there is something to expand.
    pub(super) fn has_collapsed_bottom(&self) -> bool {
        self.visible_tab().is_none() && (self.view.resource.has_logs() || !self.shells.is_empty())
    }

    /// Whether the bottom pane covers the others.
    pub(super) fn has_zoomed_bottom(&self) -> bool {
        self.bottom_size == BottomSize::Zoomed && self.visible_tab().is_some()
    }

    pub(super) fn toggle_logs(&mut self, cx: &mut Context<Self>) {
        if self.has_logs_pane() {
            self.collapse_bottom(cx);
        } else if self.view.resource.has_logs() {
            self.show_logs(cx);
        }
    }

    pub(super) fn show_logs(&mut self, cx: &mut Context<Self>) {
        self.shell = None;
        self.expand_bottom(cx);
    }

    pub(super) fn expand_bottom(&mut self, cx: &mut Context<Self>) {
        let size = match self.bottom_size {
            BottomSize::Collapsed => BottomSize::Open,
            size => size,
        };
        self.resize_bottom(size, cx);
    }

    pub(super) fn collapse_bottom(&mut self, cx: &mut Context<Self>) {
        self.resize_bottom(BottomSize::Collapsed, cx);
        self.focus_pane(Pane::Table, cx);
    }

    /// Opens the pane at what it showed last.
    pub(super) fn reopen_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bottom_tab().is_none() {
            self.shell = self.shells.last().map(|shell| shell.terminal.entity_id());
        }
        self.expand_bottom(cx);
        self.focus_bottom(window, cx);
    }

    pub(super) fn toggle_zoomed_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.bottom_tab() {
            None => {}
            Some(BottomTab::Logs) if self.has_zoomed_bottom() => self.focus_pane(Pane::Table, cx),
            Some(BottomTab::Shell(_)) if self.has_zoomed_bottom() => {
                self.resize_bottom(BottomSize::Open, cx);
                self.focus_bottom(window, cx);
            }
            Some(_) => {
                self.resize_bottom(BottomSize::Zoomed, cx);
                self.focus_bottom(window, cx);
            }
        }
    }

    pub(super) fn unzoom_bottom(&mut self, cx: &mut Context<Self>) {
        if self.bottom_size == BottomSize::Zoomed {
            self.resize_bottom(BottomSize::Open, cx);
        }
    }

    pub(super) fn resize_bottom(&mut self, size: BottomSize, cx: &mut Context<Self>) {
        self.bottom_size = size;
        // Logs are only loaded while they are on screen.
        self.update_detail(cx);
        cx.notify();
    }

    pub(super) fn focus_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_pane(Pane::Bottom, cx);
        window.focus(&self.focus_handle(cx), cx);
    }

    /// The pane, with a height unless it covers the others.
    pub(super) fn render_bottom(
        &self,
        height: Option<f32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let content = match self.visible_tab() {
            Some(BottomTab::Shell(ix)) => self.shells[ix].terminal.clone().into_any_element(),
            _ => self.logs.clone().into_any_element(),
        };
        div()
            .id("bottom")
            .map(|pane| match height {
                Some(height) => pane.flex_none().h(theme::scaled(height)),
                None => pane.flex_1().min_h_0(),
            })
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(self.pane_color(Pane::Bottom))
            // Before the shell takes the keyboard, which only the focused pane may have.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                this.focus_pane(Pane::Bottom, cx);
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                // Not when the click closed or collapsed it.
                if this.pane == Pane::Bottom {
                    window.focus(&this.focus_handle(cx), cx);
                }
            }))
            .child(self.render_bottom_bar(cx))
            .child(div().flex_1().min_h_0().child(content))
    }
}
