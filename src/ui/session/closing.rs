//! What closing a tab would end.

use gpui::{App, Context, EventEmitter, Window};

use super::{Session, changes::Subject};
use crate::ui::components::dialog::{Dialog, DialogText};

/// Emitted when the user has agreed to close the tab.
pub struct CloseConfirmed;

impl EventEmitter<CloseConfirmed> for Session {}

impl Session {
    /// What the user may not want to lose by closing the tab.
    pub fn at_stake(&self, cx: &App) -> Vec<String> {
        let count = |count: usize, one: &str| match count {
            0 => None,
            1 => Some(format!("1 {one}")),
            _ => Some(format!("{count} {one}s")),
        };
        let shells = self.shells.iter();
        let running = shells.filter(|shell| shell.terminal.read(cx).is_running());
        let has_changes = self.manifest.read(cx).has_changes(cx);
        [
            has_changes.then(|| "unsaved changes".to_string()),
            count(running.count(), "shell"),
            count(self.forwards.len(), "forwarded port"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Asks before closing the tab, which emits [`CloseConfirmed`].
    pub fn ask_to_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.question.is_some() {
            return;
        }
        let text = DialogText {
            title: "Close this tab?".into(),
            facts: vec![
                ("Cluster", self.context.clone().into()),
                ("Ends", self.at_stake(cx).join(", ").into()),
            ],
            warning: None,
            confirm: "Close".into(),
        };
        self.ask(
            Subject::Close,
            |window, cx| Dialog::new(text, window, cx),
            window,
            cx,
        );
    }
}
