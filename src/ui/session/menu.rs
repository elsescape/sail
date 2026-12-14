//! What can be done to a row, for those who would rather click.

use gpui::{Action, App, Context, EventEmitter, Pixels, Point, SharedString};

use super::{Pane, Session, bottom::BottomTab};
use crate::{
    assets::Icon,
    k8s::{Change, Resource},
    ui::{
        commands::*,
        components::menu::{MenuEntry, MenuRequest},
        manifest::Mode,
        theme,
    },
};

impl EventEmitter<MenuRequest> for Session {}

/// Whether an action makes sense for a resource.
pub(super) fn applies(action: &dyn Action, resource: &Resource) -> bool {
    let action = action.as_any();
    let name = resource.qualified_name();
    let can = |change| resource.can_change(change);
    if action.is::<ToggleDecoded>() {
        resource.is_secret()
    } else if action.is::<ToggleLogs>() || action.is::<TogglePreviousLogs>() {
        resource.has_logs()
    } else if action.is::<OpenShell>() || action.is::<Attach>() {
        resource.has_shell()
    } else if action.is::<ForwardPort>() {
        resource.can_forward()
    } else if action.is::<ShowReplicaSets>() {
        name == "deployments.apps"
    } else if action.is::<ShowNode>() {
        name == "pods"
    } else if action.is::<JumpToOwner>() {
        matches!(
            name.as_str(),
            "pods" | "replicasets.apps" | "jobs.batch" | "applications.argoproj.io"
        )
    } else if action.is::<UseNamespace>() {
        name == "namespaces"
    } else if action.is::<ToggleMark>() {
        !resource.is_containers()
    } else if action.is::<Scale>() {
        can(Change::Scale(0))
    } else if action.is::<Restart>() {
        can(Change::Restart)
    } else if action.is::<Rollback>() {
        can(Change::Rollback(0))
    } else if action.is::<SyncApp>() || action.is::<RefreshApp>() || action.is::<HardRefreshApp>() {
        can(Change::Sync)
    } else if action.is::<EditObject>() {
        !resource.is_helm()
    } else if action.is::<Cordon>() || action.is::<Uncordon>() || action.is::<Drain>() {
        can(Change::Drain)
    } else if action.is::<Trigger>() || action.is::<Suspend>() {
        can(Change::Trigger)
    } else if action.is::<Delete>() {
        can(Change::Delete)
    } else if action.is::<Kill>() {
        can(Change::Kill)
    } else {
        true
    }
}

fn entry(icon: Icon, label: impl Into<SharedString>, action: impl Action) -> MenuEntry {
    MenuEntry {
        icon,
        label: label.into(),
        keys: shortcut(&action),
        color: theme::colors().muted,
        action: Box::new(action),
    }
}

fn dangerous(icon: Icon, label: impl Into<SharedString>, action: impl Action) -> MenuEntry {
    MenuEntry {
        color: theme::colors().red,
        ..entry(icon, label, action)
    }
}

impl Session {
    /// Shows what can be done to the row at `position`, or to all rows if it is marked.
    pub(super) fn open_row_menu(
        &mut self,
        position: usize,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.question.is_some() {
            return;
        }
        self.focus_pane(Pane::Table, cx);
        // What is done must be done to the row that was clicked.
        if !self.is_marked(position) {
            self.marked.clear();
        }
        self.select(position, cx);
        let marked = self.count_marked();
        let mut groups = if marked > 1 {
            Vec::new()
        } else {
            self.look_entries(cx)
        };
        groups.extend(self.change_entries(marked));
        for group in &mut groups {
            group.retain(|entry| applies(&*entry.action, &self.view.resource));
        }
        cx.emit(MenuRequest {
            position: at,
            groups,
        });
    }

    /// What can be looked at.
    fn look_entries(&self, cx: &App) -> Vec<Vec<MenuEntry>> {
        let is_shown = |mode| self.has_manifest(mode, cx);
        let shows_logs = self.visible_tab() == Some(BottomTab::Logs);
        let shows_previous = shows_logs && self.logs.read(cx).options().previous;
        let toggle = |icon, label: &str, is_shown: bool, action: Box<dyn Action>| MenuEntry {
            icon,
            label: if is_shown {
                format!("Hide {label}")
            } else {
                let (first, rest) = label.split_at(1);
                first.to_uppercase() + rest
            }
            .into(),
            keys: shortcut(&*action),
            color: theme::colors().muted,
            action,
        };
        let mut jumps = vec![
            entry(Icon::Server, "Go to node", ShowNode),
            entry(Icon::ExternalLink, "Go to owner", JumpToOwner),
            entry(Icon::Replicas, "Go to replica sets", ShowReplicaSets),
            entry(Icon::Folder, "Use this namespace", UseNamespace),
        ];
        let lists_all = self.view.resource.namespaced && self.view.query.namespace.is_none();
        if lists_all {
            jumps.push(entry(
                Icon::Folder,
                "Filter by its namespace",
                WarpToNamespace,
            ));
        }
        let mut copies = vec![entry(Icon::Copy, "Copy name", CopyName)];
        if self.view.resource.namespaced {
            copies.push(entry(Icon::Copy, "Copy namespace", CopyNamespace));
        }
        vec![
            vec![
                MenuEntry {
                    keys: "⏎".into(),
                    ..entry(Icon::ChevronRight, "Open", Confirm)
                },
                entry(Icon::Info, "Describe", ShowDescribe),
                entry(Icon::Bell, "Events", ShowEvents),
            ],
            vec![
                toggle(
                    Icon::Logs,
                    "logs",
                    shows_logs && !shows_previous,
                    ToggleLogs.boxed_clone(),
                ),
                toggle(
                    Icon::Logs,
                    "previous logs",
                    shows_previous,
                    TogglePreviousLogs.boxed_clone(),
                ),
                entry(Icon::Terminal, "Shell", OpenShell),
                entry(Icon::Container, "Attach", Attach),
                entry(Icon::Cable, "Forward port…", ForwardPort),
            ],
            vec![
                toggle(
                    Icon::Code,
                    "YAML",
                    is_shown(Mode::Yaml),
                    ToggleYaml.boxed_clone(),
                ),
                toggle(
                    Icon::Key,
                    "decoded secret",
                    is_shown(Mode::Decoded),
                    ToggleDecoded.boxed_clone(),
                ),
                entry(Icon::Edit, "Edit…", EditObject),
            ],
            jumps,
            copies,
        ]
    }

    /// What changes the cluster, and to how many objects.
    fn change_entries(&self, marked: usize) -> Vec<Vec<MenuEntry>> {
        let label = |verb: &str| match marked {
            0 | 1 => format!("{verb}…"),
            _ => format!("{verb} {marked} objects…"),
        };
        let mark = match self.is_marked(self.selected) {
            true => "Unmark",
            false => "Mark",
        };
        let mut marks = vec![entry(Icon::Check, mark, ToggleMark)];
        if marked > 0 {
            marks.push(entry(Icon::Close, "Clear marks", ClearMarks));
        }
        let delete = if self.view.resource.is_releases() {
            "Uninstall"
        } else {
            "Delete"
        };
        let suspend = if self.is_suspended() {
            entry(Icon::Play, label("Resume"), Suspend)
        } else {
            entry(Icon::Minimize, label("Suspend"), Suspend)
        };
        vec![
            marks,
            vec![
                entry(Icon::Play, label("Run now"), Trigger),
                suspend,
                entry(Icon::Layers, label("Scale"), Scale),
                entry(Icon::Restart, label("Restart"), Restart),
                entry(Icon::History, label("Roll back"), Rollback),
                entry(Icon::GitBranch, label("Sync"), SyncApp),
                entry(Icon::Refresh, label("Refresh"), RefreshApp),
                entry(Icon::Refresh, label("Hard refresh"), HardRefreshApp),
                entry(Icon::Close, label("Cordon"), Cordon),
                entry(Icon::Check, label("Uncordon"), Uncordon),
            ],
            vec![
                dangerous(Icon::ExternalLink, label("Drain"), Drain),
                dangerous(Icon::Trash, label(delete), Delete),
                dangerous(Icon::Close, label("Kill"), Kill),
            ],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    #[test]
    fn offers_what_makes_sense() {
        let able = |action: &dyn Action| -> Vec<String> {
            let resources = CATALOG.iter().map(|entry| entry.resource());
            let able = resources.filter(|resource| applies(action, resource));
            able.map(|resource| resource.plural).collect()
        };
        assert_eq!(able(&Kill), ["pods"]);
        assert_eq!(able(&OpenShell), ["pods"]);
        assert_eq!(able(&Drain), ["nodes"]);
        assert_eq!(able(&Trigger), ["cronjobs"]);
        assert_eq!(able(&ToggleDecoded), ["secrets"]);
        assert_eq!(able(&Rollback), ["releases"]);
        assert_eq!(able(&SyncApp), ["applications"]);
        assert_eq!(able(&Delete).len(), CATALOG.len());
        assert_eq!(able(&EditObject).len(), CATALOG.len() - 1);
        assert!(!applies(&Delete, &Resource::containers()));
    }
}
