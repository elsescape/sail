use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, rgb};

use super::{Workspace, short_name};
use crate::{
    assets::Icon,
    ui::{
        commands::DuplicateTab,
        components::icon,
        resource_style::cluster_color,
        session::{Connection, Session},
        theme,
    },
};

impl Workspace {
    pub(super) fn add_tab(&mut self, context: String, cx: &mut Context<Self>) {
        self.tabs.push(cx.new(|cx| Session::new(context, cx)));
    }

    /// Shows the tab at `ix` and gives it the keyboard.
    pub(super) fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = ix.min(self.tabs.len().saturating_sub(1));
        for (ix, tab) in self.tabs.iter().enumerate() {
            let active = ix == self.active;
            tab.update(cx, |session, cx| session.set_active(active, cx));
        }
        self.focus_content(window, cx);
        cx.notify();
    }

    pub(super) fn open_context(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_tab(name, cx);
        self.activate(self.tabs.len() - 1, window, cx);
    }

    pub(super) fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        self.popup = None;
        self.tabs.remove(ix);
        let active = if ix < self.active {
            self.active - 1
        } else {
            self.active
        };
        self.activate(active, window, cx);
    }

    pub(super) fn cycle_tab(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.popup = None;
            self.activate((self.active + step) % self.tabs.len(), window, cx);
        }
    }

    pub(super) fn duplicate_tab(
        &mut self,
        _: &DuplicateTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session() {
            let context = session.read(cx).context().to_string();
            self.open_context(context, window, cx);
        }
    }

    pub(super) fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tabs: Vec<_> = (0..self.tabs.len())
            .map(|ix| self.render_tab(ix, cx))
            .collect();
        div()
            .flex_none()
            .h(theme::scaled(34.))
            .flex()
            .items_center()
            .bg(rgb(theme::PANEL))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .id("tabs")
                    .h_full()
                    .min_w_0()
                    .flex()
                    .overflow_x_scroll()
                    .children(tabs),
            )
            .child(
                div()
                    .id("new-tab")
                    .flex_none()
                    .px_3()
                    .cursor_pointer()
                    .text_color(rgb(theme::MUTED))
                    .rounded_sm()
                    .hover(|button| button.bg(rgb(theme::HOVER)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.pick_context(true, window, cx);
                    }))
                    .child(icon(Icon::Plus, theme::MUTED)),
            )
    }

    pub(super) fn render_tab(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let session = self.tabs[ix].read(cx);
        let active = ix == self.active;
        let color = match session.connection() {
            Connection::Connecting => theme::YELLOW,
            Connection::Ready(_) => theme::GREEN,
            Connection::Failed(_) => theme::RED,
        };
        let wheel = icon(Icon::Wheel, cluster_color(session.context()));
        let title: SharedString = short_name(session.context()).to_string().into();
        div()
            .id(("tab", ix))
            .flex_none()
            .h_full()
            .max_w(theme::scaled(260.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
            .when(active, |tab| tab.bg(rgb(theme::BACKGROUND)))
            .when(!active, |tab| tab.hover(|tab| tab.bg(rgb(theme::HOVER))))
            .on_click(cx.listener(move |this, _, window, cx| this.activate(ix, window, cx)))
            .child(wheel)
            .child(div().min_w_0().truncate().child(title))
            .child(
                div()
                    .flex_none()
                    .size(theme::scaled(7.))
                    .rounded_full()
                    .bg(rgb(color)),
            )
            .child(
                div()
                    .id("close")
                    .flex_none()
                    .px_1()
                    .rounded_sm()
                    .text_color(rgb(theme::MUTED))
                    .hover(|button| button.bg(rgb(theme::BORDER)).text_color(rgb(theme::TEXT)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tab(ix, window, cx);
                    }))
                    .child(icon(Icon::Close, theme::MUTED)),
            )
            .into_any_element()
    }
}
