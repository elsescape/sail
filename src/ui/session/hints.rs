//! A few keys that make sense for what the user is doing, for the status bar.

use gpui::{Action, App, SharedString, Window};

use super::{Pane, Session, bottom::BottomTab, menu::applies};
use crate::ui::commands::*;

/// Keys and what they do.
pub type Hint = (SharedString, &'static str);

impl Session {
    /// What the user can do next, given where the keyboard is.
    pub fn hints(&self, window: &Window, cx: &App) -> Vec<Hint> {
        let typed = |keys: &str, label| (SharedString::from(keys.to_string()), label);
        if self.question.is_some() {
            // The dialog has its own buttons.
            Vec::new()
        } else if self.is_filtering(window, cx) {
            vec![typed("⏎", "Done"), typed("esc", "Clear")]
        } else if self.is_editing(window, cx) {
            vec![key(&SaveEdit, "Save"), typed("esc", "Cancel")]
        } else if self.searched_text(window, cx).is_some() {
            vec![
                typed("⏎", "Next match"),
                typed("⇧⏎", "Previous match"),
                typed("esc", "Close"),
            ]
        } else if self.typing_in_shell(window, cx) {
            // `m` would be typed into the shell.
            vec![
                key(&SwitchToShell, "Back to the table"),
                typed(&display_keys("cmd-enter"), self.zoom_label()),
            ]
        } else {
            match self.pane {
                Pane::Table => self.table_hints(),
                Pane::Bottom if self.visible_tab() == Some(BottomTab::Logs) => vec![
                    typed("0–6", "Range"),
                    key(&ToggleTimestamps, "Timestamps"),
                    key(
                        &ToggleWrap,
                        if self.logs.read(cx).text().read(cx).wraps() {
                            "Unwrap"
                        } else {
                            "Wrap"
                        },
                    ),
                    key(&Find, "Find"),
                    key(&ZoomPane, self.zoom_label()),
                    typed("esc", "Back"),
                ],
                Pane::Bottom | Pane::Detail => self.text_hints(cx),
            }
        }
    }

    fn table_hints(&self) -> Vec<Hint> {
        let resource = &self.view.resource;
        let lists_all = resource.namespaced && self.view.query.namespace.is_none();
        // Not what opens a pane, as its tab shows the key already.
        let mut hints: Vec<(Box<dyn Action>, &'static str)> = vec![
            (Box::new(OpenShell), "Shell"),
            (Box::new(EditObject), "Edit"),
            (Box::new(Rollback), "Roll back"),
            (Box::new(SyncApp), "Sync"),
            (Box::new(RefreshApp), "Refresh"),
            (Box::new(StartFilter), "Filter"),
        ];
        // Beside the other filter.
        if lists_all {
            hints.push((Box::new(WarpToNamespace), "Filter by namespace"));
        }
        hints.push((Box::new(SwitchNamespace), "Namespace"));
        hints.push((Box::new(SwitchResource), "Resource"));
        if resource.qualified_name() == "namespaces" {
            hints.push((Box::new(UseNamespace), "Use"));
        }
        let mut hints: Vec<Hint> = hints
            .into_iter()
            .filter(|(action, _)| applies(&**action, resource))
            .map(|(action, label)| key(&*action, label))
            .collect();
        hints.push(key(&ZoomPane, self.zoom_label()));
        hints.push(("?".into(), "All keys"));
        hints
    }

    fn text_hints(&self, cx: &App) -> Vec<Hint> {
        let shows_yaml = self.pane == Pane::Bottom
            && self.visible_tab() == Some(BottomTab::Manifest)
            && !self.manifest.read(cx).is_editing();
        let mut hints = vec![
            key(&Find, "Find"),
            // Rather than ⌘⇧C, which works everywhere.
            ("c".into(), "Copy"),
            key(&ToggleFolds, "Fold"),
        ];
        if shows_yaml && applies(&EditObject, &self.view.resource) {
            hints.push(key(&EditObject, "Edit"));
        }
        hints.push(key(&ZoomPane, self.zoom_label()));
        hints.push(("esc".into(), "Back"));
        hints
    }

    /// What the key that fills the window with a pane does now.
    fn zoom_label(&self) -> &'static str {
        if self.zoomed.is_some() || self.has_zoomed_bottom() {
            "Restore"
        } else {
            "Full screen"
        }
    }
}

/// The keys of an action, as listed with every command.
fn key(action: &dyn Action, label: &'static str) -> Hint {
    (shortcut(action), label)
}
