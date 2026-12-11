//! Changing the cluster, always after asking.

use std::time::Duration;

use gpui::{Context, Entity, Focusable, SharedString, Subscription, Task, Window, prelude::*};

use super::{CloseConfirmed, Pane, Session};
use crate::{
    k8s::{self, Change, Cluster, Edit, ObjectRef, PortPair},
    ui::components::dialog::{Dialog, DialogEvent, DialogText},
};

const NOTICE_TIME: Duration = Duration::from_secs(5);
/// Errors take longer to read.
const ERROR_TIME: Duration = Duration::from_secs(20);

/// A question that has to be answered first.
pub(super) struct Question {
    pub(super) dialog: Entity<Dialog>,
    subject: Subject,
    _subscription: Subscription,
}

/// What a question is about.
pub(super) enum Subject {
    Change {
        cluster: Cluster,
        /// Fixed when asking, as the selection can move while the rows refresh.
        object: ObjectRef,
        change: Change,
    },
    Save(Edit),
    Forward {
        cluster: Cluster,
        object: ObjectRef,
    },
    /// Losing what was edited.
    Discard,
    /// Closing the tab.
    Close,
}

/// How a change went.
pub(super) struct Notice {
    pub(super) text: SharedString,
    pub(super) is_error: bool,
    _expiry: Task<()>,
}

impl Session {
    pub(super) fn ask_to_change(
        &mut self,
        change: Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.question.is_some() || self.is_filtering(window, cx) {
            return;
        }
        let (Some(cluster), Some(object)) = (self.cluster().cloned(), self.selected_object())
        else {
            return;
        };
        // Not the object's resource, as deleting a container must not delete its pod.
        if !self.view.resource.can_change(change) {
            return;
        }
        // Show what is selected, and later how it went.
        self.focus_pane(Pane::Table, cx);
        let text = self.question_text(change, &object);
        let subject = Subject::Change {
            cluster,
            object,
            change,
        };
        let dialog = |window: &mut Window, cx: &mut Context<Dialog>| {
            let dialog = Dialog::new(text, window, cx);
            match change {
                Change::Scale(_) => dialog.with_input("Number of replicas", window, cx),
                _ => dialog,
            }
        };
        self.ask(subject, dialog, window, cx);
    }

    pub(super) fn ask(
        &mut self,
        subject: Subject,
        dialog: impl FnOnce(&mut Window, &mut Context<Dialog>) -> Dialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = cx.new(|cx| dialog(window, cx));
        let subscription = cx.subscribe_in(&dialog, window, Self::on_answer);
        self.question = Some(Question {
            dialog,
            subject,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// What tells one object from another.
    pub(super) fn facts(context: &str, object: &ObjectRef) -> Vec<(&'static str, String)> {
        let name = format!("{}/{}", object.resource.plural, object.name);
        let mut facts = vec![("Name", name), ("Cluster", context.to_string())];
        if let Some(namespace) = &object.namespace {
            facts.insert(1, ("Namespace", namespace.clone()));
        }
        facts
    }

    fn question_text(&self, change: Change, object: &ObjectRef) -> DialogText {
        let verb = match change {
            Change::Delete => "Delete",
            Change::Kill => "Kill",
            Change::Restart => "Restart",
            Change::Scale(_) => "Scale",
        };
        let warning = match change {
            Change::Delete if object.resource.qualified_name() == "namespaces" => {
                Some("Everything in the namespace is deleted with it.")
            }
            Change::Kill => Some("The pod gets no time to shut down cleanly."),
            _ => None,
        };
        let mut facts = Self::facts(&self.context, object);
        // What the table says now, such as 2/3.
        if let Change::Scale(_) = change
            && let Some(row) = self.selected_row()
            && let Some(column) = ["READY", "DESIRED"]
                .into_iter()
                .find_map(|name| self.table.column(name))
            && let Some(count) = row.cells.get(column)
        {
            facts.push(("Replicas", count.clone()));
        }
        DialogText {
            title: format!("{verb} this {}?", object.resource.singular_name()).into(),
            facts: facts
                .into_iter()
                .map(|(name, value)| (name, value.into()))
                .collect(),
            warning: warning.map(Into::into),
            confirm: verb.into(),
        }
    }

    fn on_answer(
        &mut self,
        _: &Entity<Dialog>,
        event: &DialogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(question) = &mut self.question else {
            return;
        };
        if let DialogEvent::Confirmed(typed) = event
            && let Subject::Change {
                change: Change::Scale(replicas),
                ..
            } = &mut question.subject
        {
            match typed.trim().parse() {
                Ok(typed) => *replicas = typed,
                // Not a number; let the user correct it.
                Err(_) => return,
            }
        }
        let mut ports = Vec::new();
        if let DialogEvent::Confirmed(typed) = event
            && let Subject::Forward { .. } = question.subject
        {
            match PortPair::parse_all(typed) {
                Ok(typed) => ports = typed,
                Err(error) => {
                    let dialog = question.dialog.clone();
                    dialog.update(cx, |dialog, cx| dialog.show_error(error.to_string(), cx));
                    return;
                }
            }
        }
        let subject = self.question.take().map(|question| question.subject);
        window.focus(&self.focus_handle(cx), cx);
        if let (DialogEvent::Confirmed(_), Some(subject)) = (event, subject) {
            match subject {
                Subject::Change {
                    cluster,
                    object,
                    change,
                } => self.apply_change(change, cluster, object, cx),
                Subject::Save(edit) => self.apply_edit(edit, window, cx),
                Subject::Forward { cluster, object } => {
                    for ports in ports {
                        self.forward(&cluster, &object, ports, cx);
                    }
                }
                Subject::Discard => self.close_editor(window, cx),
                Subject::Close => cx.emit(CloseConfirmed),
            }
        }
        cx.notify();
    }

    fn apply_change(
        &mut self,
        change: Change,
        cluster: Cluster,
        object: ObjectRef,
        cx: &mut Context<Self>,
    ) {
        // Detached, so that closing the tab does not leave the change half done.
        cx.spawn(async move |this, cx| {
            let result = k8s::spawn(async move { cluster.change(&object, change).await }).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(output) => this.notify_user(output, false, cx),
                    Err(error) => this.notify_user(format!("{error:#}"), true, cx),
                }
                this.reload(cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn notify_user(&mut self, text: String, is_error: bool, cx: &mut Context<Self>) {
        let time = if is_error { ERROR_TIME } else { NOTICE_TIME };
        let expiry = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            this.update(cx, |this, cx| {
                this.notice = None;
                cx.notify();
            })
            .ok();
        });
        self.notice = Some(Notice {
            text: text.trim().to_string().into(),
            is_error,
            _expiry: expiry,
        });
        cx.notify();
    }
}
