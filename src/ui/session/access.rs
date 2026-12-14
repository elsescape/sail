//! Whether a cluster may be changed: by default, not until the user allows it.

use std::collections::HashMap;

use gpui::{App, Context, Global, Window};

use super::{Session, changes::Subject};
use crate::{
    assets::Icon,
    k8s::Change,
    settings,
    ui::{
        components::dialog::{Dialog, DialogText},
        theme,
    },
};

/// What the user chose for each context, until Sail quits; other contexts are as the settings
/// say: those the user always allows may be changed, and others as clusters open.
#[derive(Default)]
struct ReadOnly(HashMap<String, bool>);

impl Global for ReadOnly {}

/// Something that changes the cluster, to do once it may.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Write {
    Change(Change),
    /// Opening the editor.
    Edit,
    /// Applying what was edited.
    Save,
    /// A shell in a container, or what it runs, which can do anything there.
    Shell {
        attached: bool,
    },
}

/// Whether `context` may not be changed now.
pub fn is_read_only(context: &str, cx: &App) -> bool {
    let chosen = cx.try_global::<ReadOnly>().and_then(|it| it.0.get(context));
    chosen.copied().unwrap_or_else(|| {
        settings::opens_read_only(cx) && !settings::is_always_writable(context, cx)
    })
}

pub fn set_read_only(context: &str, read_only: bool, cx: &mut App) {
    cx.default_global::<ReadOnly>()
        .0
        .insert(context.into(), read_only);
    // Every tab of the cluster shows it.
    cx.refresh_windows();
}

impl Session {
    pub(super) fn is_read_only(&self, cx: &App) -> bool {
        is_read_only(&self.context, cx)
    }

    /// Whether `write` may go ahead; if not, asks the user to allow changes, and then does it.
    pub(super) fn may_write(
        &mut self,
        write: Write,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_read_only(cx) {
            return true;
        }
        self.ask_to_allow_changes(Some(write), window, cx);
        false
    }

    /// Makes the cluster read-only right away, or asks before it may be changed.
    pub(super) fn toggle_read_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_read_only(cx) {
            self.ask_to_allow_changes(None, window, cx);
        } else {
            set_read_only(&self.context, true, cx);
            self.notify_user(format!("{} is read-only", self.context), false, cx);
        }
    }

    fn ask_to_allow_changes(
        &mut self,
        write: Option<Write>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.question.is_some() {
            return;
        }
        let text = DialogText {
            title: "Allow changes to this cluster?".into(),
            facts: vec![("Cluster", self.context.clone().into())],
            warning: Some(
                "It is read-only. Once allowed, every tab of it can change it: until Sail quits, \
                 or from now on."
                    .into(),
            ),
            confirm: "Allow until Sail quits".into(),
        };
        let dialog = |window: &mut Window, cx: &mut Context<Dialog>| {
            Dialog::new(text, window, cx)
                .with_look(Icon::LockOpen, theme::colors().orange)
                .with_alternative("Always allow")
        };
        self.ask(Subject::AllowChanges(write), dialog, window, cx);
    }

    /// Lets the cluster be changed, from now on too if `always`, and goes on with what the user
    /// was about to do.
    pub(super) fn allow_changes(
        &mut self,
        write: Option<Write>,
        always: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if always {
            settings::set_always_writable(&self.context, true, cx);
        }
        set_read_only(&self.context, false, cx);
        match write {
            Some(Write::Change(change)) => self.ask_to_change(change, window, cx),
            Some(Write::Edit) => self.edit_selected(window, cx),
            Some(Write::Save) => self.save_edit(window, cx),
            Some(Write::Shell { attached }) => self.open_terminal(attached, window, cx),
            None => self.notify_user(format!("{} can be changed", self.context), false, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn clusters_are_read_only_until_allowed(cx: &mut TestAppContext) {
        cx.update(|cx| {
            assert!(is_read_only("prod", cx));
            set_read_only("dev", false, cx);
            assert!(!is_read_only("dev", cx));
            assert!(is_read_only("prod", cx));
            set_read_only("dev", true, cx);
            assert!(is_read_only("dev", cx));
            set_read_only("dev", false, cx);
            settings::set_always_writable("dev", true, cx);
            // Until Sail quits, then always.
            cx.remove_global::<ReadOnly>();
            assert!(!is_read_only("dev", cx));
            assert!(is_read_only("prod", cx));
        });
    }
}
