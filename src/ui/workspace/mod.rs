//! The window: tabs, the popups over them, and switching between the two.

mod displays;
mod menus;
mod popups;
mod preferences;
mod quitting;
mod restoring;
mod shortcuts;
mod status_bar;
mod tabs;
mod terminating;
#[cfg(test)]
mod tests;
mod windows;

pub use self::{
    restoring::restore_windows, tabs::titlebar, terminating::ask_before_quitting,
    windows::open_window,
};

use gpui::{
    App, Context, Entity, EntityId, FocusHandle, Focusable, Window, deferred, div, prelude::*, px,
    rgb,
};

use self::{menus::OpenMenu, popups::Popup, preferences::Page, quitting::QuitQuestion};
use super::{commands::*, components::icon, session::Session, theme};
use crate::{assets::Icon, settings};

const ZOOM_STEP: f32 = 0.1;

pub struct Workspace {
    focus_handle: FocusHandle,
    tabs: Vec<Entity<Session>>,
    active: usize,
    popup: Option<Popup>,
    menu: Option<OpenMenu>,
    quit_question: Option<QuitQuestion>,
    /// The tab that is to show another cluster, if the user agrees.
    switching: Option<(EntityId, String)>,
    /// The session of the tab that is being dragged.
    dragged: Option<EntityId>,
}

impl Workspace {
    /// Opens a tab for each of `contexts`, or asks for one if there are none.
    pub fn new(contexts: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut workspace = Self::empty(window, cx);
        for context in contexts {
            workspace.add_tab(context, window, cx);
        }
        workspace.activate(0, window, cx);
        if workspace.tabs.is_empty() {
            workspace.pick_context(true, window, cx);
        }
        workspace
    }

    /// The content of a window, without tabs yet.
    fn empty(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::register(window, cx);
        Self::forget_when_closed(window, cx);
        cx.observe_window_bounds(window, |this, window, cx| this.remember(window, cx))
            .detach();
        // The system may turn dark or light at any time.
        cx.observe_window_appearance(window, |_, _, cx| theme::apply(cx))
            .detach();
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.may_close_window(window, cx))
                .unwrap_or(true)
        });
        Self {
            focus_handle: cx.focus_handle(),
            tabs: Vec::new(),
            active: 0,
            popup: None,
            menu: None,
            quit_question: None,
            switching: None,
            dragged: None,
        }
    }

    fn session(&self) -> Option<&Entity<Session>> {
        self.tabs.get(self.active)
    }

    fn focus_content(&self, window: &mut Window, cx: &mut App) {
        let handle = match self.session() {
            Some(session) => session.focus_handle(cx),
            None => self.focus_handle.clone(),
        };
        window.focus(&handle, cx);
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let zoom = settings::layout(cx).zoom;
        window.set_rem_size(px(theme::REM * zoom));
        let hints = self
            .session()
            .map(|session| session.read(cx).hints(window, cx))
            .unwrap_or_default();
        let content = match self.session() {
            Some(session) => session.clone().into_any_element(),
            None => div()
                .size_full()
                .flex()
                .flex_col()
                .gap_4()
                .items_center()
                .justify_center()
                .text_color(rgb(theme::colors().muted))
                .child(icon(Icon::Sailboat, theme::colors().accent).size(theme::scaled(56.)))
                .child("Press ⌘T to open a cluster")
                .into_any_element(),
        };
        div()
            .key_context(WORKSPACE_CONTEXT)
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::colors().background))
            .text_color(rgb(theme::colors().text))
            .text_size(theme::scaled(13.))
            .on_action(cx.listener(|this, _: &ShowCommands, window, cx| {
                this.pick_command(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowShortcuts, window, cx| {
                this.show_preferences(Page::Shortcuts, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowPreferences, window, cx| {
                this.show_preferences(Page::General, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.pick_context(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchContext, window, cx| {
                this.pick_context(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchResource, window, cx| {
                this.pick_resource(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchNamespace, window, cx| {
                this.pick_namespace(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ConnectThrough, window, cx| {
                this.pick_jump_host(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| this.quit(window, cx)))
            .on_action(cx.listener(|this, _: &DetachTab, window, cx| {
                this.detach_tab(this.active, None, window, cx);
            }))
            .on_action(cx.listener(|this, _: &AttachTab, window, cx| {
                this.attach_tab(this.active, window, cx);
            }))
            .on_action(cx.listener(|this, _: &MergeWindows, window, cx| {
                this.merge_windows(window, cx);
            }))
            .on_action(cx.listener(Self::duplicate_tab))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.close_tab(this.active, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.cycle_tab(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.cycle_tab(this.tabs.len().saturating_sub(1), window, cx);
            }))
            .on_action(cx.listener(|this, tab: &ActivateTab, window, cx| {
                if tab.0 < this.tabs.len() {
                    this.popup = None;
                    this.activate(tab.0, window, cx);
                }
            }))
            .on_action(cx.listener(|_, _: &ZoomIn, _, cx| zoom_by(ZOOM_STEP, cx)))
            .on_action(cx.listener(|_, _: &ZoomOut, _, cx| zoom_by(-ZOOM_STEP, cx)))
            .on_action(cx.listener(|_, _: &ResetZoom, _, cx| {
                settings::set_zoom(1.0, cx);
                cx.refresh_windows();
            }))
            .child(self.render_tabs(window, cx))
            .child(div().flex_1().min_h_0().child(content))
            .child(Self::render_status_bar(hints, cx))
            // Above the dividers, which are deferred too.
            .children(
                self.popup
                    .as_ref()
                    .map(|popup| deferred(popup.view.clone()).with_priority(2)),
            )
            .children(
                self.menu
                    .as_ref()
                    .map(|open| deferred(open.menu.clone()).with_priority(2)),
            )
            .children(
                self.quit_question
                    .as_ref()
                    .map(|question| deferred(question.dialog.clone()).with_priority(3)),
            )
    }
}

fn zoom_by(step: f32, cx: &mut App) {
    settings::set_zoom(settings::layout(cx).zoom + step, cx);
    cx.refresh_windows();
}

/// The readable end of a name such as `arn:aws:eks:us-east-1:123:cluster/dev`.
fn short_name(name: &str) -> &str {
    if name.starts_with("arn:") {
        name.rsplit('/').next().unwrap_or(name)
    } else {
        name
    }
}
