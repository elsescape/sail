//! Changing the cluster, always after asking.

use std::time::Duration;

use gpui::{Context, Entity, Focusable, SharedString, Subscription, Task, Window, prelude::*};

use super::{CloseConfirmed, Pane, Session, access::Write};
use crate::{
    k8s::{self, Change, Cluster, Edit, ObjectRef, PortPair, Resource},
    ui::{
        components::dialog::{Dialog, DialogEvent, DialogText},
        detail::Detail,
        manifest::Manifest,
    },
};

const NOTICE_TIME: Duration = Duration::from_secs(5);
/// Errors take longer to read.
const ERROR_TIME: Duration = Duration::from_secs(20);

/// How many names of objects to list.
const MAX_NAMES: usize = 10;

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
        objects: Vec<ObjectRef>,
        change: Change,
    },
    Save(Edit),
    Forward {
        cluster: Cluster,
        object: ObjectRef,
    },
    /// Letting a read-only cluster be changed, to go on with this.
    AllowChanges(Option<Write>),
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
        // Not the object's resource, as deleting a container must not delete its pod.
        if !self.view.resource.can_change(change) {
            // The same key may do something else here.
            cx.propagate();
            return;
        }
        if self.question.is_some() || self.is_filtering(window, cx) {
            return;
        }
        let mut objects = self.targets();
        // A release goes back to one revision only, the selected one.
        if self.view.resource.is_revisions() {
            objects = self.selected_object().into_iter().collect();
        }
        let Some(cluster) = self.cluster().filter(|_| !objects.is_empty()).cloned() else {
            return;
        };
        if !self.may_write(Write::Change(change), window, cx) {
            return;
        }
        // Show what is selected, and later how it went.
        self.focus_pane(Pane::Table, cx);
        let text = self.question_text(change, &objects);
        // A revision is rolled back to itself.
        let is_revision = self.view.resource.is_revisions();
        let subject = Subject::Change {
            cluster,
            objects,
            change,
        };
        let dialog = |window: &mut Window, cx: &mut Context<Dialog>| {
            let dialog = Dialog::new(text, window, cx);
            match change {
                Change::Scale(_) => dialog.with_input("Number of replicas", window, cx),
                Change::Rollback(_) if !is_revision => {
                    dialog.with_input("Revision, or none for the one before", window, cx)
                }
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

    /// Whether the selected cron job does not run.
    pub(super) fn is_suspended(&self) -> bool {
        let column = self.table.column("SUSPEND");
        let row = self.selected_row();
        row.zip(column)
            .and_then(|(row, column)| row.cells.get(column))
            .is_some_and(|cell| cell == "True")
    }

    /// What tells several objects from others.
    fn many_facts(context: &str, objects: &[ObjectRef]) -> Vec<(&'static str, String)> {
        let namespace = &objects[0].namespace;
        let is_shared = objects.iter().all(|object| object.namespace == *namespace);
        let mut names: Vec<_> = objects
            .iter()
            .map(|object| match &object.namespace {
                Some(namespace) if !is_shared => format!("{namespace}/{}", object.name),
                _ => object.name.clone(),
            })
            .collect();
        if names.len() > MAX_NAMES {
            let more = names.split_off(MAX_NAMES - 1).len();
            names.push(format!("and {more} more"));
        }
        let names = names.into_iter().enumerate();
        let mut facts: Vec<_> = names
            .map(|(ix, name)| (if ix == 0 { "Names" } else { "" }, name))
            .collect();
        if let Some(namespace) = namespace
            && is_shared
        {
            facts.push(("Namespace", namespace.clone()));
        }
        facts.push(("Cluster", context.to_string()));
        facts
    }

    fn question_text(&self, change: Change, objects: &[ObjectRef]) -> DialogText {
        let resource = &objects[0].resource;
        let (verb, _) = verbs(change, resource);
        let warning = match change {
            Change::Delete if resource.qualified_name() == "namespaces" => {
                Some("Everything in the namespace is deleted with it.")
            }
            Change::Kill => Some("The pod gets no time to shut down cleanly."),
            Change::Sync => Some(
                "Argo CD applies what Git has, which undoes changes made in the cluster since.",
            ),
            Change::Drain => Some(
                "All pods are moved to other nodes. What they keep in emptyDir volumes is lost.",
            ),
            _ => None,
        };
        let (title, mut facts) = match objects {
            [_] if resource.is_revisions() => (
                format!("{verb} to this revision?"),
                Self::facts(&self.context, &objects[0]),
            ),
            [object] => (
                format!("{verb} this {}?", resource.singular_name()),
                Self::facts(&self.context, object),
            ),
            _ => (
                format!("{verb} {} {}?", objects.len(), resource.plural),
                Self::many_facts(&self.context, objects),
            ),
        };
        // What the table says now, such as 2/3.
        if let (Change::Scale(_), [_]) = (change, objects)
            && let Some(row) = self.selected_row()
            && let Some(column) = ["READY", "DESIRED"]
                .into_iter()
                .find_map(|name| self.table.column(name))
            && let Some(count) = row.cells.get(column)
        {
            facts.push(("Replicas", count.clone()));
        }
        if let (Change::Rollback(_), [object]) = (change, objects)
            && object.resource.is_revisions()
            && let Some((release, revision)) = object.name.rsplit_once('/')
        {
            facts[0] = ("Release", release.to_string());
            facts.push(("To revision", revision.to_string()));
        } else if let (Change::Rollback(_), [_]) = (change, objects)
            && let Some(row) = self.selected_row()
            && let Some(column) = self.table.column("REVISION")
            && let Some(revision) = row.cells.get(column)
        {
            facts.push(("Revision", format!("{revision} now")));
        }
        DialogText {
            title: title.into(),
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
                Err(_) => {
                    let dialog = question.dialog.clone();
                    let error = "Type how many there should be, such as 3";
                    dialog.update(cx, |dialog, cx| dialog.show_error(error, cx));
                    return;
                }
            }
        }
        if let DialogEvent::Confirmed(typed) = event
            && let Subject::Change {
                change: Change::Rollback(revision),
                ..
            } = &mut question.subject
        {
            match typed.trim() {
                "" => *revision = 0,
                typed => match typed.parse() {
                    Ok(typed) => *revision = typed,
                    Err(_) => {
                        let dialog = question.dialog.clone();
                        let error = "Type the number of a revision, such as 3";
                        dialog.update(cx, |dialog, cx| dialog.show_error(error, cx));
                        return;
                    }
                },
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
        let always = matches!(event, DialogEvent::ConfirmedAlternative);
        let agreed = always || matches!(event, DialogEvent::Confirmed(_));
        if let (true, Some(subject)) = (agreed, subject) {
            match subject {
                Subject::Change {
                    cluster,
                    objects,
                    change,
                } => self.apply_change(change, cluster, objects, cx),
                Subject::Save(edit) => self.apply_edit(edit, window, cx),
                Subject::Forward { cluster, object } => {
                    for ports in ports {
                        self.forward(&cluster, &object, ports, cx);
                    }
                }
                Subject::AllowChanges(write) => self.allow_changes(write, always, window, cx),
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
        objects: Vec<ObjectRef>,
        cx: &mut Context<Self>,
    ) {
        self.marked.clear();
        let what = match &objects[..] {
            [object] => object.name.clone(),
            [first, ..] => format!("{} {}", objects.len(), first.resource.plural),
            [] => return,
        };
        let (_, done) = verbs(change, &objects[0].resource);
        if change == Change::Drain {
            self.notify_user(
                format!("draining {what}, which may take minutes"),
                false,
                cx,
            );
        }
        // Detached, so that closing the tab does not leave the change half done.
        cx.spawn(async move |this, cx| {
            let mut output = String::new();
            let mut errors = Vec::new();
            let count = objects.len();
            for object in objects {
                let cluster = cluster.clone();
                match k8s::spawn(async move { cluster.change(&object, change).await }).await {
                    Ok(text) => output = text,
                    Err(error) => errors.push(format!("{error:#}")),
                }
            }
            this.update(cx, |this, cx| {
                match &errors[..] {
                    // Which would only say that it was patched.
                    [] if count == 1
                        && !matches!(
                            change,
                            Change::Suspend(_) | Change::Sync | Change::Refresh { .. }
                        ) =>
                    {
                        this.notify_user(output, false, cx)
                    }
                    [] => this.notify_user(format!("{what} {done}"), false, cx),
                    [error] if count == 1 => this.notify_user(error.clone(), true, cx),
                    [error, ..] => {
                        let text = format!("{} of {count} not {done}: {error}", errors.len());
                        this.notify_user(text, true, cx);
                    }
                }
                this.reload(cx);
                this.detail.update(cx, Detail::reload);
                this.manifest.update(cx, Manifest::reload);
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

/// What to call a change, before and after it is made.
fn verbs(change: Change, resource: &Resource) -> (&'static str, &'static str) {
    match change {
        Change::Delete if resource.is_releases() => ("Uninstall", "uninstalled"),
        Change::Delete => ("Delete", "deleted"),
        Change::Kill => ("Kill", "killed"),
        Change::Restart => ("Restart", "restarted"),
        Change::Scale(_) => ("Scale", "scaled"),
        Change::Cordon => ("Cordon", "cordoned"),
        Change::Uncordon => ("Uncordon", "uncordoned"),
        Change::Drain => ("Drain", "drained"),
        Change::Trigger => ("Run", "started"),
        Change::Suspend(true) => ("Suspend", "suspended"),
        Change::Suspend(false) => ("Resume", "resumed"),
        Change::Rollback(_) => ("Roll back", "rolled back"),
        Change::Sync => ("Sync", "syncing"),
        Change::Refresh { hard: false } => ("Refresh", "refreshing"),
        Change::Refresh { hard: true } => ("Hard refresh", "refreshing"),
    }
}
