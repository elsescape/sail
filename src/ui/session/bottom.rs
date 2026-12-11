//! The pane below the table, with tabs for the logs and any shells: collapsed to a bar, open, or
//! covering the other panes.

use gpui::{
    App, ClickEvent, Context, Entity, EntityId, FocusHandle, Focusable, SharedString, Subscription,
    Window, div, prelude::*, rgb,
};

use super::{Pane, Session};
use crate::{
    assets::Icon,
    k8s::ObjectRef,
    ui::{
        commands::OpenShell,
        components::{icon, icon_button, tab, tooltip},
        terminal::{self, Process, Terminal},
        text_view::copy_button,
        theme,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BottomSize {
    Collapsed,
    Open,
    Zoomed,
}

/// A shell in a pod. It stays open while the user looks at something else.
pub(super) struct Shell {
    object: ObjectRef,
    terminal: Entity<Terminal>,
    _subscription: Subscription,
}

#[derive(Clone, Copy)]
pub(super) enum BottomTab {
    Logs,
    /// Position in the shells.
    Shell(usize),
}

impl Session {
    /// What there is to show, whether or not the pane is collapsed.
    fn bottom_tab(&self) -> Option<BottomTab> {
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

    /// The shell that the user types into.
    pub(super) fn focused_shell(&self, cx: &App) -> Option<FocusHandle> {
        match self.visible_tab() {
            Some(BottomTab::Shell(ix)) if self.pane == Pane::Bottom => {
                Some(self.shells[ix].terminal.focus_handle(cx))
            }
            _ => None,
        }
    }

    /// Takes the keyboard away from shells that should not have it.
    pub(super) fn sync_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.typing_in_shell(window, cx)
            && self
                .focused_shell(cx)
                .is_none_or(|shell| !shell.is_focused(window))
        {
            let this = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                this.update(cx, |this, cx| window.focus(&this.focus_handle(cx), cx))
                    .ok();
            });
        }
    }

    /// Whether a shell has the keyboard.
    pub(super) fn typing_in_shell(&self, window: &Window, cx: &App) -> bool {
        self.shells
            .iter()
            .any(|shell| shell.terminal.focus_handle(cx).is_focused(window))
    }

    pub(super) fn toggle_logs(&mut self, cx: &mut Context<Self>) {
        if self.has_logs_pane() {
            self.collapse_bottom(cx);
        } else if self.view.resource.has_logs() {
            self.show_logs(cx);
        }
    }

    fn show_logs(&mut self, cx: &mut Context<Self>) {
        self.shell = None;
        self.expand_bottom(cx);
    }

    fn expand_bottom(&mut self, cx: &mut Context<Self>) {
        let size = match self.bottom_size {
            BottomSize::Collapsed => BottomSize::Open,
            size => size,
        };
        self.resize_bottom(size, cx);
    }

    fn collapse_bottom(&mut self, cx: &mut Context<Self>) {
        self.resize_bottom(BottomSize::Collapsed, cx);
        self.focus_pane(Pane::Table, cx);
    }

    /// Opens the pane at what it showed last.
    fn reopen_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn resize_bottom(&mut self, size: BottomSize, cx: &mut Context<Self>) {
        self.bottom_size = size;
        // Logs are only loaded while they are on screen.
        self.update_detail(cx);
        cx.notify();
    }

    fn focus_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_pane(Pane::Bottom, cx);
        window.focus(&self.focus_handle(cx), cx);
    }

    /// Opens a shell in the selected pod, or goes back to the one that is open already.
    pub(super) fn open_shell(
        &mut self,
        _: &OpenShell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.view.resource.has_shell() {
            // The same key does something else here.
            cx.propagate();
            return;
        }
        if self.question.is_some() || self.is_filtering(window, cx) {
            return;
        }
        let (Some(cluster), Some(object)) = (self.cluster(), self.selected_object()) else {
            return;
        };
        let open = self
            .shells
            .iter()
            .find(|shell| shell.object == object && shell.terminal.read(cx).is_running());
        if let Some(shell) = open {
            self.show_shell(shell.terminal.entity_id(), window, cx);
            return;
        }
        let process = match Process::start(cluster.shell(&object)) {
            Ok(process) => process,
            Err(error) => {
                self.notify_user(format!("cannot open a shell: {error}"), true, cx);
                return;
            }
        };
        let terminal = cx.new(|cx| Terminal::new(process, cx));
        let subscription = cx.subscribe_in(
            &terminal,
            window,
            |this, terminal, _: &terminal::Closed, window, cx| {
                this.close_shell(terminal.entity_id(), window, cx);
            },
        );
        let id = terminal.entity_id();
        self.shells.push(Shell {
            object,
            terminal,
            _subscription: subscription,
        });
        self.show_shell(id, window, cx);
    }

    fn shell_position(&self, id: EntityId) -> Option<usize> {
        self.shells
            .iter()
            .position(|shell| shell.terminal.entity_id() == id)
    }

    fn show_shell(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        self.shell = Some(id);
        self.expand_bottom(cx);
        self.focus_bottom(window, cx);
    }

    /// Moves the keyboard from the shell to the table, or the other way.
    pub(super) fn switch_to_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.typing_in_shell(window, cx) {
            self.focus_pane(Pane::Table, cx);
            window.focus(&self.focus_handle(cx), cx);
            return;
        }
        let shell = self
            .shell
            .or_else(|| Some(self.shells.last()?.terminal.entity_id()));
        if let Some(id) = shell {
            self.show_shell(id, window, cx);
        }
    }

    fn close_shell(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.shell_position(id) else {
            return;
        };
        let had_focus = self.shells[ix].terminal.focus_handle(cx).is_focused(window);
        self.shells.remove(ix);
        if self.shell == Some(id) {
            self.shell = None;
            self.resize_bottom(BottomSize::Collapsed, cx);
            if self.pane == Pane::Bottom {
                self.focus_pane(Pane::Table, cx);
            }
        }
        if had_focus {
            window.focus(&self.focus_handle(cx), cx);
        }
        cx.notify();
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

    /// The tabs and buttons of the pane, which is all there is of it while it is collapsed.
    pub(super) fn render_bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let visible = self.visible_tab();
        let selected_shell = match visible {
            Some(BottomTab::Shell(ix)) => Some(ix),
            _ => None,
        };
        let logs = self.view.resource.has_logs().then(|| {
            tab("logs-tab", Icon::Logs, "Logs".into(), self.has_logs_pane())
                .tooltip(tooltip("Logs", "l"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_logs(cx);
                    this.focus_bottom(window, cx);
                }))
        });
        let shells = self.shells.iter().enumerate().map(|(ix, shell)| {
            let id = shell.terminal.entity_id();
            let name = SharedString::from(shell.object.name.clone());
            let title = format!("Shell in {}", shell.object.slash_name());
            tab(
                ("shell-tab", id),
                Icon::Terminal,
                name,
                selected_shell == Some(ix),
            )
            .tooltip(tooltip(title, "s"))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.show_shell(id, window, cx);
            }))
            .child(
                icon_button("close-shell", Icon::Close, theme::MUTED)
                    .size(theme::scaled(18.))
                    .tooltip(tooltip("End this shell", ""))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_shell(id, window, cx);
                    })),
            )
        });
        let bar = div()
            .id("bottom-bar")
            .flex_none()
            .h(theme::scaled(theme::BAR_HEIGHT))
            .pl(theme::scaled(theme::TAB_GUTTER))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .bg(rgb(theme::PANEL))
            .border_color(rgb(theme::BORDER))
            .children(logs)
            .children(shells);
        if visible.is_none() {
            return bar
                .border_t_1()
                .cursor_pointer()
                .hover(|bar| bar.bg(rgb(theme::HOVER)))
                .on_click(cx.listener(|this, _, window, cx| this.reopen_bottom(window, cx)))
                .child(div().flex_1())
                .child(icon(Icon::ChevronUp, theme::MUTED).mr_1());
        }
        let (zoom_icon, zoom_label) = if self.has_zoomed_bottom() {
            (Icon::Minimize, "Restore")
        } else {
            (Icon::Maximize, "Fill the window")
        };
        let logs = self.logs.read(cx);
        let (title, logs_text) = (logs.title(), logs.text().clone());
        let has_logs = self.has_logs_pane();
        bar.border_b_1()
            .child(
                div()
                    .id("bottom-title")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px_2()
                    .flex()
                    .items_center()
                    .text_color(rgb(theme::MUTED))
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        if event.click_count() == 2 {
                            cx.stop_propagation();
                            this.toggle_zoomed_bottom(window, cx);
                        }
                    }))
                    .when(has_logs, |bar| bar.child(div().truncate().child(title))),
            )
            .when(has_logs, |bar| bar.child(copy_button(&logs_text, cx)))
            .child(
                icon_button("zoom", zoom_icon, theme::MUTED)
                    .tooltip(tooltip(zoom_label, ""))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_zoomed_bottom(window, cx);
                    })),
            )
            .child(
                icon_button("collapse", Icon::ChevronDown, theme::MUTED)
                    .tooltip(tooltip("Collapse", ""))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.collapse_bottom(cx);
                    })),
            )
    }
}
