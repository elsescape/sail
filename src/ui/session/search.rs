//! Finding text in the details and logs, and folding the details.

use gpui::{App, Context, Div, Entity, InteractiveElement, Window};

use super::{Pane, Session};
use crate::{
    settings,
    ui::{commands::*, text_view::TextView},
};

impl Session {
    pub(super) fn register_search_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &Find, window, cx| this.find(window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| {
                this.step_match(TextView::next_match, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FindPrevious, window, cx| {
                this.step_match(TextView::previous_match, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleFolds, _, cx| {
                let text = this.detail.read(cx).text().clone();
                text.update(cx, TextView::toggle_folds);
            }))
    }

    /// Searches the logs if they are focused, or else the details.
    pub(super) fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.question.is_some() {
            return;
        }
        if self.pane != Pane::Bottom || !self.has_logs_pane() {
            self.focus_pane(Pane::Detail, cx);
        }
        if let Some(text) = self.texts(cx).first() {
            text.update(cx, |text, cx| text.open_search(window, cx));
        }
        cx.notify();
    }

    fn step_match(
        &mut self,
        step: impl FnOnce(&mut TextView, &mut Context<TextView>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.text_to_search(window, cx) {
            Some(text) => text.update(cx, step),
            None => self.find(window, cx),
        }
    }

    /// Returns whether there was a search to close.
    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.text_to_search(window, cx)
            .is_some_and(|text| text.update(cx, |text, cx| text.close_search(window, cx)))
    }

    /// The text on screen with a search, preferably the one that the user types into.
    fn text_to_search(&self, window: &Window, cx: &App) -> Option<Entity<TextView>> {
        let mut open = self
            .texts(cx)
            .into_iter()
            .filter(|text| text.read(cx).has_search());
        self.searched_text(window, cx).or_else(|| open.next())
    }

    /// The text for which the user is typing what to find.
    pub(super) fn searched_text(&self, window: &Window, cx: &App) -> Option<Entity<TextView>> {
        let texts = [self.detail.read(cx).text(), self.logs.read(cx).text()];
        texts
            .into_iter()
            .find(|text| text.read(cx).is_searching(window, cx))
            .cloned()
    }

    /// Whether the user is typing what to find in text that is no longer on screen.
    pub(super) fn is_searching_out_of_sight(&self, window: &Window, cx: &App) -> bool {
        self.searched_text(window, cx).is_some_and(|text| {
            if text == *self.logs.read(cx).text() {
                !self.has_logs_pane()
            } else {
                self.has_zoomed_bottom() || settings::layout(cx).right_collapsed
            }
        })
    }
}
