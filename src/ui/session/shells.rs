//! Shells in pods, and on this computer.

use gpui::{
    App, Context, Entity, EntityId, FocusHandle, Focusable, Subscription, Window, prelude::*,
};

use std::io;

use super::{
    Connection, Pane, Session,
    access::Write,
    bottom::{BottomSize, BottomState, BottomTab},
};
use crate::{
    k8s::{ObjectRef, ShellCommand},
    ui::{
        commands::OpenShell,
        terminal::{self, Process, Terminal},
    },
};

/// Where a shell runs.
#[derive(Clone, PartialEq)]
pub(super) enum Target {
    Pod {
        object: Box<ObjectRef>,
        /// Whether this is what the container runs, rather than a shell beside it.
        attached: bool,
    },
    /// The user's own shell, to log in again or run a command, with kubectl set to this cluster.
    Local,
}

/// A shell in a pod, or on this computer. It stays open while the user looks at something else.
pub(super) struct Shell {
    pub(super) target: Target,
    pub(super) terminal: Entity<Terminal>,
    /// What the pane was like before, to go back to.
    replaced: BottomState,
    _subscription: Subscription,
}

impl Session {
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
        self.open_terminal(false, window, cx);
    }

    /// Connects to what the selected container runs.
    pub(super) fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view.resource.has_shell()
            && self.question.is_none()
            && !self.is_filtering(window, cx)
        {
            self.open_terminal(true, window, cx);
        }
    }

    pub(super) fn open_terminal(
        &mut self,
        is_attached: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(cluster), Some(object)) = (self.cluster().cloned(), self.selected_object())
        else {
            return;
        };
        let command = if is_attached {
            cluster.attach(&object)
        } else {
            cluster.shell(&object)
        };
        let target = Target::Pod {
            object: Box::new(object),
            attached: is_attached,
        };
        if self.show_running(&target, window, cx) {
            return;
        }
        let write = Write::Shell {
            attached: is_attached,
        };
        if !self.may_write(write, window, cx) {
            return;
        }
        self.start_shell(target, Ok(command), window, cx);
    }

    /// Opens the user's own shell, or goes back to it. Unlike a shell in a pod, it does not wait
    /// for a connection, as logging in again is what it is most often for.
    pub(super) fn open_local_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.question.is_some() || self.show_running(&Target::Local, window, cx) {
            return;
        }
        // Not limited by read-only mode, which cannot know what is typed in it.
        let command = ShellCommand::local(&self.context);
        self.start_shell(Target::Local, command, window, cx);
    }

    /// Shows the shell for `target` that is open already, if there is one.
    fn show_running(
        &mut self,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let open = self
            .shells
            .iter()
            .find(|shell| shell.target == *target && shell.terminal.read(cx).is_running());
        let Some(id) = open.map(|shell| shell.terminal.entity_id()) else {
            return false;
        };
        self.show_shell(id, window, cx);
        true
    }

    fn start_shell(
        &mut self,
        target: Target,
        command: io::Result<ShellCommand>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let process = match command.and_then(Process::start) {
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
        let replaced = match self.preferred_tab {
            // Other shells are not what the user wants to see after this one.
            BottomTab::Shell(_) => (BottomTab::Logs, BottomSize::Collapsed),
            tab => (tab, self.bottom_size),
        };
        self.shells.push(Shell {
            target,
            terminal,
            replaced,
            _subscription: subscription,
        });
        self.show_shell(id, window, cx);
    }

    pub(super) fn shell_position(&self, id: EntityId) -> Option<usize> {
        self.shells
            .iter()
            .position(|shell| shell.terminal.entity_id() == id)
    }

    pub(super) fn show_shell(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        self.show_tab(BottomTab::Shell(id), cx);
        self.focus_bottom(window, cx);
    }

    /// Moves the keyboard from the shell to the table, or the other way.
    pub(super) fn switch_to_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.typing_in_shell(window, cx) {
            self.focus_pane(Pane::Table, cx);
            window.focus(&self.focus_handle(cx), cx);
            return;
        }
        let shell = match self.preferred_tab {
            BottomTab::Shell(id) => Some(id),
            _ => self.shells.last().map(|shell| shell.terminal.entity_id()),
        };
        if let Some(id) = shell {
            self.show_shell(id, window, cx);
        }
    }

    pub(super) fn close_shell(
        &mut self,
        id: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.shell_position(id) else {
            return;
        };
        let had_focus = self.shells[ix].terminal.focus_handle(cx).is_focused(window);
        let shell = self.shells.remove(ix);
        let replaced = shell.replaced;
        if self.preferred_tab == BottomTab::Shell(id) {
            self.restore_bottom(replaced, cx);
            if self.pane == Pane::Bottom {
                self.focus_pane(Pane::Table, cx);
            }
        }
        if had_focus {
            window.focus(&self.focus_handle(cx), cx);
        }
        if shell.target == Target::Local {
            self.retry_after_login(cx);
        }
        cx.notify();
    }

    /// Whether the user's own shell is on screen.
    pub(super) fn shows_local_terminal(&self) -> bool {
        match self.visible_tab() {
            Some(BottomTab::Shell(id)) => self
                .shell_position(id)
                .is_some_and(|ix| self.shells[ix].target == Target::Local),
            _ => false,
        }
    }

    /// Asks the cluster again at once if it failed, as the user may have just logged in again,
    /// rather than at the next retry, which can be a while.
    pub(super) fn retry_after_login(&mut self, cx: &mut Context<Self>) {
        if matches!(self.connection, Connection::Failed(_)) {
            self.connect(cx);
        } else if self.error.is_some() {
            self.reload(cx);
        }
    }

    /// The shell that the user types into.
    pub(super) fn focused_shell(&self, cx: &App) -> Option<FocusHandle> {
        match self.visible_tab() {
            Some(BottomTab::Shell(id)) if self.pane == Pane::Bottom => {
                let ix = self.shell_position(id)?;
                Some(self.shells[ix].terminal.focus_handle(cx))
            }
            _ => None,
        }
    }

    /// Takes the keyboard away from shells, searches and editors that should not have it.
    pub(super) fn sync_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let in_wrong_shell = self.typing_in_shell(window, cx)
            && self
                .focused_shell(cx)
                .is_none_or(|shell| !shell.is_focused(window));
        if in_wrong_shell || self.is_typing_out_of_sight(window, cx) {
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
}
