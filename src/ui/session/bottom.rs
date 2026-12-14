//! The pane below the table: the logs, YAML, a shell, or forwarded ports.

use gpui::{App, Context, Entity, EntityId, Focusable, Window, div, prelude::*, rgb};

use super::{Pane, Session};
use crate::k8s::{LogOptions, LogRange};
use crate::ui::{manifest::Mode, text_view::TextView, theme};

/// The pane can be a bar of tabs, open, or cover the other panes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BottomSize {
    Collapsed,
    Open,
    Zoomed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BottomTab {
    Logs,
    /// The YAML, whether or not it is being edited.
    Manifest,
    Shell(EntityId),
    Forwards,
}

/// What the pane is like.
pub(super) type BottomState = (BottomTab, BottomSize);

impl Session {
    /// What there is to show, whether or not the pane is collapsed.
    pub(super) fn bottom_tab(&self) -> BottomTab {
        match self.preferred_tab {
            BottomTab::Shell(id) if self.shell_position(id).is_some() => BottomTab::Shell(id),
            BottomTab::Forwards if !self.forwards.is_empty() => BottomTab::Forwards,
            BottomTab::Manifest => BottomTab::Manifest,
            _ if self.view.resource.has_logs() => BottomTab::Logs,
            _ => BottomTab::Manifest,
        }
    }

    /// What is on screen.
    pub(super) fn visible_tab(&self) -> Option<BottomTab> {
        (self.bottom_size != BottomSize::Collapsed).then(|| self.bottom_tab())
    }

    /// The text on screen, unless it is a shell.
    pub(super) fn bottom_text(&self, cx: &App) -> Option<Entity<TextView>> {
        match self.visible_tab()? {
            BottomTab::Logs => Some(self.logs.read(cx).text().clone()),
            BottomTab::Manifest => Some(self.manifest.read(cx).text().clone()),
            BottomTab::Shell(_) | BottomTab::Forwards => None,
        }
    }

    /// Whether the bottom pane covers the others.
    pub(super) fn has_zoomed_bottom(&self) -> bool {
        self.bottom_size == BottomSize::Zoomed
    }

    /// Shows or hides the logs, or those from before a restart.
    pub(super) fn toggle_logs(&mut self, previous: bool, cx: &mut Context<Self>) {
        let mut options = LogOptions {
            previous,
            ..self.logs.read(cx).options()
        };
        if previous {
            // It may have been long ago.
            options.range = LogRange::Tail;
        }
        let is_visible = self.visible_tab() == Some(BottomTab::Logs);
        if is_visible && self.logs.read(cx).options() == options {
            self.collapse_bottom(cx);
        } else if self.view.resource.has_logs() {
            self.show_tab(BottomTab::Logs, cx);
            self.logs
                .update(cx, |logs, cx| logs.set_options(options, cx));
            self.focus_pane(Pane::Bottom, cx);
        }
    }

    /// Changes which logs are shown.
    pub(super) fn change_logs(
        &mut self,
        change: impl FnOnce(&mut LogOptions),
        cx: &mut Context<Self>,
    ) {
        self.logs.update(cx, |logs, cx| {
            let mut options = logs.options();
            change(&mut options);
            logs.set_options(options, cx);
        });
        cx.notify();
    }

    pub(super) fn toggle_manifest(
        &mut self,
        mode: Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_manifest(mode, cx) {
            self.collapse_bottom(cx);
        } else if Mode::of(&self.view.resource).contains(&mode) {
            self.show_manifest(mode, cx);
            self.focus_bottom(window, cx);
        }
    }

    pub(super) fn show_forwards(&mut self, cx: &mut Context<Self>) {
        if self.forwards.is_empty() {
            self.notify_user("no ports are forwarded".into(), false, cx);
        } else {
            self.show_tab(BottomTab::Forwards, cx);
            self.focus_pane(Pane::Bottom, cx);
        }
    }

    /// Whether the YAML, or decoded data, is on screen.
    pub(super) fn has_manifest(&self, mode: Mode, cx: &App) -> bool {
        let manifest = self.manifest.read(cx);
        self.visible_tab() == Some(BottomTab::Manifest)
            && (manifest.is_editing() || manifest.mode() == mode)
    }

    pub(super) fn show_manifest(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.show_tab(BottomTab::Manifest, cx);
        self.manifest
            .update(cx, |manifest, cx| manifest.set_mode(mode, cx));
    }

    pub(super) fn show_tab(&mut self, tab: BottomTab, cx: &mut Context<Self>) {
        self.preferred_tab = tab;
        self.expand_bottom(cx);
    }

    /// Opens the pane until it loses focus, unless it is open already.
    pub(super) fn expand_bottom(&mut self, cx: &mut Context<Self>) {
        if self.bottom_size == BottomSize::Collapsed {
            self.resize_bottom(BottomSize::Open, cx);
            self.peeking_bottom = true;
        }
    }

    /// Collapses the pane, or opens it to stay open.
    pub(super) fn toggle_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.visible_tab().is_some() {
            self.collapse_bottom(cx);
        } else {
            self.reopen_bottom(window, cx);
        }
    }

    pub(super) fn collapse_bottom(&mut self, cx: &mut Context<Self>) {
        self.resize_bottom(BottomSize::Collapsed, cx);
        self.focus_pane(Pane::Table, cx);
    }

    /// Opens the pane at what it showed last, to stay open.
    pub(super) fn reopen_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.expand_bottom(cx);
        self.focus_bottom(window, cx);
        self.pin_bottom();
    }

    /// Keeps the pane open when it loses focus, as it was opened with the mouse or on purpose.
    pub(super) fn pin_bottom(&mut self) {
        self.peeking_bottom = false;
    }

    pub(super) fn toggle_zoomed_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let takes_keys = match self.bottom_tab() {
            BottomTab::Shell(_) => true,
            BottomTab::Manifest => self.manifest.read(cx).is_editing(),
            BottomTab::Logs | BottomTab::Forwards => false,
        };
        if !self.has_zoomed_bottom() {
            self.resize_bottom(BottomSize::Zoomed, cx);
            self.focus_bottom(window, cx);
        } else if takes_keys {
            self.resize_bottom(BottomSize::Open, cx);
            self.focus_bottom(window, cx);
        } else {
            self.resize_bottom(BottomSize::Open, cx);
            self.focus_pane(Pane::Table, cx);
        }
    }

    pub(super) fn unzoom_bottom(&mut self, cx: &mut Context<Self>) {
        if self.bottom_size == BottomSize::Zoomed {
            self.resize_bottom(BottomSize::Open, cx);
        }
    }

    /// Puts the pane back as it was. If it filled the window, the table fills it in its place,
    /// rather than the window going back to all panes.
    pub(super) fn restore_bottom(&mut self, (tab, size): BottomState, cx: &mut Context<Self>) {
        let filled = self.has_zoomed_bottom();
        self.preferred_tab = tab;
        self.resize_bottom(size, cx);
        if filled && size != BottomSize::Zoomed {
            self.set_zoomed(Some(Pane::Table), cx);
        }
    }

    pub(super) fn resize_bottom(&mut self, size: BottomSize, cx: &mut Context<Self>) {
        self.bottom_size = size;
        if size == BottomSize::Collapsed {
            self.peeking_bottom = false;
        }
        // Logs and YAML are only loaded while they are on screen.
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
        let content = match self.bottom_tab() {
            BottomTab::Forwards => self.render_forwards(cx),
            BottomTab::Logs => self.logs.clone().into_any_element(),
            BottomTab::Manifest => self.manifest.clone().into_any_element(),
            BottomTab::Shell(id) => {
                let shell = self.shell_position(id).map(|ix| &self.shells[ix]);
                div()
                    .size_full()
                    .children(shell.map(|shell| shell.terminal.clone()))
                    .into_any_element()
            }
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
            .bg(rgb(theme::colors().panel))
            .border_1()
            .border_color(self.pane_color(Pane::Bottom))
            // Before the shell takes the keyboard, which only the focused pane may have.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                this.focus_pane(Pane::Bottom, cx);
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                // Not when the click closed or collapsed it.
                let is_searching = this.searched_text(window, cx).is_some();
                if this.pane == Pane::Bottom && !is_searching {
                    window.focus(&this.focus_handle(cx), cx);
                }
            }))
            .child(self.render_bottom_bar(cx))
            .child(div().flex_1().min_h_0().child(content))
    }
}
