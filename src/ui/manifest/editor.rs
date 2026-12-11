//! Editing the YAML of an object, in place of showing it.

use anyhow::{Context as _, Result};
use gpui::{App, Context, Entity, FocusHandle, SharedString, Task, prelude::*};

use super::Manifest;
use crate::{
    k8s::{self, Cluster, Draft, Edit, ObjectRef},
    ui::text_view::TextView,
};

pub struct Editor {
    pub(super) object: ObjectRef,
    pub(super) text: Entity<TextView>,
    /// Absent until it is loaded.
    draft: Option<Draft>,
    /// Why the changes cannot be saved.
    pub(super) error: Option<SharedString>,
    pub(super) is_saving: bool,
    _loading: Task<()>,
}

impl Manifest {
    /// Opens an editor for `object`, in place of one for another object without changes.
    pub fn edit(&mut self, cluster: Cluster, object: ObjectRef, cx: &mut Context<Self>) {
        let is_open = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.object == object);
        if is_open || self.has_changes(cx) || self.is_saving() {
            return;
        }
        let text = cx.new(TextView::editor);
        text.update(cx, |text, _| text.set_numbered(true));
        let loaded = object.clone();
        let loading = cx.spawn(async move |this, cx| {
            let draft = k8s::spawn(async move { cluster.draft(&loaded).await }).await;
            this.update(cx, |this, cx| this.show_draft(draft, cx)).ok();
        });
        self.editor = Some(Editor {
            object,
            text,
            draft: None,
            error: None,
            is_saving: false,
            _loading: loading,
        });
        cx.notify();
    }

    fn show_draft(&mut self, draft: Result<Draft>, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        editor.text.update(cx, |text, cx| match &draft {
            Ok(draft) => text.edit(draft.yaml(), cx),
            Err(error) => text.show_error(format!("{error:#}"), cx),
        });
        editor.draft = draft.ok();
        cx.notify();
    }

    /// What has the keyboard while editing.
    pub fn editor_focus(&self, cx: &App) -> Option<FocusHandle> {
        let text = self.editor.as_ref()?.text.read(cx);
        text.editor_focus().cloned()
    }

    pub fn is_editing(&self) -> bool {
        self.editor.is_some()
    }

    /// Whether there are changes that closing the editor would lose.
    pub fn has_changes(&self, cx: &App) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.text.read(cx).is_changed())
    }

    pub fn is_saving(&self) -> bool {
        self.editor.as_ref().is_some_and(|editor| editor.is_saving)
    }

    /// What the user changed, if anything.
    pub fn changes(&self, cx: &App) -> Result<Option<Edit>> {
        let editor = self.editor.as_ref().context("nothing is being edited")?;
        let draft = editor.draft.as_ref().context("not loaded yet")?;
        draft.edit(&editor.text.read(cx).edited_text())
    }

    pub fn start_saving(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.editor {
            editor.is_saving = true;
            editor.error = None;
            // What is typed meanwhile would be lost.
            editor.text.update(cx, |text, _| text.set_locked(true));
            cx.notify();
        }
    }

    /// Shows why the changes could not be saved.
    pub fn show_edit_error(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.editor {
            editor.is_saving = false;
            editor.error = Some(format!("{error:#}").into());
            editor.text.update(cx, |text, _| text.set_locked(false));
            cx.notify();
        }
    }

    pub fn close_editor(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        cx.notify();
    }
}
