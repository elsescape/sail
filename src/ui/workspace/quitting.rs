//! Asking before quitting, if that would end something.

use gpui::{Context, Entity, Subscription, Window, prelude::*};

use super::{Workspace, short_name};
use crate::ui::components::dialog::{Dialog, DialogEvent, DialogText};

pub(super) struct QuitQuestion {
    pub(super) dialog: Entity<Dialog>,
    _subscription: Subscription,
}

impl Workspace {
    pub(super) fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_quit(window, cx) {
            cx.quit();
        }
    }

    /// Whether nothing is lost by quitting. Asks the user if something is.
    pub(super) fn may_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let at_stake: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|tab| {
                let session = tab.read(cx);
                let at_stake = session.at_stake(cx).join(", ");
                let cluster = short_name(session.context());
                (!at_stake.is_empty()).then(|| format!("{at_stake} in {cluster}"))
            })
            .collect();
        if at_stake.is_empty() {
            return true;
        }
        if self.quit_question.is_some() {
            return false;
        }
        self.popup = None;
        let facts = at_stake.into_iter().enumerate();
        let text = DialogText {
            title: "Quit Sail?".into(),
            facts: facts
                .map(|(ix, what)| (if ix == 0 { "Ends" } else { "" }, what.into()))
                .collect(),
            warning: None,
            confirm: "Quit".into(),
        };
        let dialog = cx.new(|cx| Dialog::new(text, window, cx));
        let subscription = cx.subscribe_in(&dialog, window, |this, _, event, window, cx| {
            this.quit_question = None;
            this.focus_content(window, cx);
            cx.notify();
            if let DialogEvent::Confirmed(_) = event {
                cx.quit();
            }
        });
        self.quit_question = Some(QuitQuestion {
            dialog,
            _subscription: subscription,
        });
        cx.notify();
        false
    }
}
