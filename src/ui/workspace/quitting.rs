//! Asking before closing a window or quitting, if that would end something.

use gpui::{BorrowAppContext, Context, Entity, Global, Subscription, Window, prelude::*};

use super::{Workspace, short_name};
use crate::{
    ui::{
        components::dialog::{Dialog, DialogEvent, DialogText},
        session::Session,
    },
    update,
};

pub(super) struct QuitQuestion {
    pub(super) dialog: Entity<Dialog>,
    _subscription: Subscription,
}

/// Whether the user has agreed to quit.
#[derive(Default)]
struct QuitConfirmed(bool);

impl Global for QuitConfirmed {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Closing {
    Window,
    App,
}

impl Workspace {
    pub(super) fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_quit_from(window, cx) {
            cx.quit();
        }
    }

    /// Whether nothing is lost by quitting. Asks the user in this window if something is.
    pub(super) fn may_quit_from(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if cx.default_global::<QuitConfirmed>().0 {
            return true;
        }
        let mut tabs = self.tabs.clone();
        tabs.extend(Self::other_tabs(window, cx));
        self.may_close(Closing::App, &tabs, window, cx)
    }

    /// Whether nothing is lost by closing the window. Asks the user if something is.
    pub(super) fn may_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let tabs = self.tabs.clone();
        self.may_close(Closing::Window, &tabs, window, cx)
    }

    fn may_close(
        &mut self,
        what: Closing,
        tabs: &[Entity<Session>],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let at_stake: Vec<_> = tabs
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
        let (title, confirm) = match what {
            Closing::Window => ("Close this window?", "Close"),
            Closing::App => ("Quit Sail?", "Quit"),
        };
        let facts = at_stake.into_iter().enumerate();
        let text = DialogText {
            title: title.into(),
            facts: facts
                .map(|(ix, what)| (if ix == 0 { "Ends" } else { "" }, what.into()))
                .collect(),
            warning: None,
            confirm: confirm.into(),
        };
        let dialog = cx.new(|cx| Dialog::new(text, window, cx));
        let subscription = cx.subscribe_in(&dialog, window, move |this, _, event, window, cx| {
            this.quit_question = None;
            this.focus_content(window, cx);
            cx.notify();
            if let DialogEvent::Dismissed = event {
                // Not later, when the user quits for another reason.
                update::restart_on_quit(false, cx);
            }
            if let DialogEvent::Confirmed(_) = event {
                match what {
                    Closing::Window => window.remove_window(),
                    Closing::App => {
                        cx.set_global(QuitConfirmed(true));
                        cx.quit();
                    }
                }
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
