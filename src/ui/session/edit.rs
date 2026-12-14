//! Editing the selected object.

use gpui::{App, Context, FocusHandle, Window};

use super::{Pane, Session, access::Write, bottom::BottomTab, changes::Subject};
use crate::{
    k8s::{self, Edit, ObjectRef},
    ui::{
        components::dialog::{Dialog, DialogText},
        detail::Detail,
        manifest::Manifest,
    },
};

/// How many changes to list before saving, where the values are not shown.
const MAX_CHANGES: usize = 8;
/// How many unchanged lines to show around those that changed.
const DIFF_CONTEXT: usize = 3;

impl Session {
    /// Opens the selected object in an editor, or goes back to one with changes.
    pub(super) fn edit_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.question.is_some() || self.is_filtering(window, cx) {
            return;
        }
        let (Some(cluster), Some(object)) = (self.cluster().cloned(), self.selected_object())
        else {
            return;
        };
        // Helm keeps them, and upgrades them from charts.
        if object.resource.is_helm() {
            return;
        }
        // Containers are a part of the YAML of their pod.
        let object = ObjectRef {
            container: None,
            ..object
        };
        if !self.manifest.read(cx).is_editing() {
            if !self.may_write(Write::Edit, window, cx) {
                return;
            }
            self.before_edit = Some((self.preferred_tab, self.bottom_size));
        }
        self.manifest
            .update(cx, |manifest, cx| manifest.edit(cluster, object, cx));
        self.focus_editor(window, cx);
    }

    fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_tab(BottomTab::Manifest, cx);
        self.focus_bottom(window, cx);
    }

    /// The editor, if the keyboard is meant for it.
    pub(super) fn focused_editor(&self, cx: &App) -> Option<FocusHandle> {
        let is_visible = self.visible_tab() == Some(BottomTab::Manifest);
        let focus = self.manifest.read(cx).editor_focus(cx)?;
        (is_visible && self.pane == Pane::Bottom).then_some(focus)
    }

    /// Whether the user is typing into the editor.
    pub(super) fn is_editing(&self, window: &Window, cx: &App) -> bool {
        self.manifest
            .read(cx)
            .editor_focus(cx)
            .is_some_and(|focus| focus.is_focused(window))
    }

    pub(super) fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let manifest = self.manifest.read(cx);
        if self.question.is_some() || !manifest.is_editing() || manifest.is_saving() {
            return;
        }
        // The cluster may have been made read-only while editing.
        if !self.may_write(Write::Save, window, cx) {
            return;
        }
        let manifest = self.manifest.read(cx);
        match manifest.changes(cx) {
            Ok(Some(edit)) => self.ask_to_save(edit, window, cx),
            Ok(None) => {
                self.notify_user("nothing was changed".into(), false, cx);
                self.close_editor(window, cx);
            }
            Err(error) => self
                .manifest
                .update(cx, |manifest, cx| manifest.show_edit_error(&error, cx)),
        }
    }

    fn ask_to_save(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        let mut facts = Self::facts(&self.context, edit.object());
        // Secret values are not for showing, so a secret only lists what changed.
        let is_secret = edit.object().resource.is_secret();
        let diff = if is_secret {
            let mut changes = edit.changes();
            if changes.len() > MAX_CHANGES {
                let more = changes.split_off(MAX_CHANGES - 1).len();
                changes.push(format!("and {more} more"));
            }
            facts.extend(changes.into_iter().enumerate().map(|(ix, change)| {
                let name = if ix == 0 { "Changes" } else { "" };
                (name, change)
            }));
            Vec::new()
        } else {
            edit.diff(DIFF_CONTEXT)
        };
        let text = DialogText {
            title: format!("Save this {}?", edit.object().resource.singular_name()).into(),
            facts: facts
                .into_iter()
                .map(|(name, value)| (name, value.into()))
                .collect(),
            warning: None,
            confirm: "Save".into(),
        };
        // The user has asked for it already, so enter agrees.
        self.ask(
            Subject::Save(edit),
            |window, cx| {
                Dialog::new(text, window, cx)
                    .with_confirm_selected()
                    .with_diff(diff)
            },
            window,
            cx,
        );
    }

    /// Asks before losing changes.
    fn ask_to_discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.question.is_some() {
            return;
        }
        let text = DialogText {
            title: "Discard your changes?".into(),
            facts: Vec::new(),
            warning: None,
            confirm: "Discard".into(),
        };
        self.focus_editor(window, cx);
        self.ask(
            Subject::Discard,
            |window, cx| Dialog::new(text, window, cx),
            window,
            cx,
        );
    }

    pub(super) fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let manifest = self.manifest.read(cx);
        if !manifest.is_editing() || manifest.is_saving() {
            return;
        }
        if manifest.has_changes(cx) {
            self.ask_to_discard(window, cx);
        } else {
            self.close_editor(window, cx);
        }
    }

    pub(super) fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.manifest.update(cx, Manifest::close_editor);
        let before = self.before_edit.take();
        // Unless the user is looking at something else meanwhile.
        if self.preferred_tab == BottomTab::Manifest
            && let Some(before) = before
        {
            self.restore_bottom(before, cx);
        }
        self.focus_pane(Pane::Table, cx);
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn apply_edit(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cluster) = self.cluster().cloned() else {
            return;
        };
        self.manifest.update(cx, Manifest::start_saving);
        // Detached, so that closing the tab does not leave the change half done.
        cx.spawn_in(window, async move |this, cx| {
            let name = edit.object().slash_name();
            let result = k8s::spawn(async move { cluster.save(&edit).await }).await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    this.notify_user(format!("{name} edited"), false, cx);
                    this.close_editor(window, cx);
                    this.reload(cx);
                    this.detail.update(cx, Detail::reload);
                    this.manifest.update(cx, Manifest::reload);
                }
                Err(error) => this
                    .manifest
                    .update(cx, |manifest, cx| manifest.show_edit_error(&error, cx)),
            })
            .ok();
        })
        .detach();
    }
}
