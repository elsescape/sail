//! The bottom pane: logs of the selected object.

use std::time::Duration;

use gpui::{Action, Context, Entity, SharedString, Window, div, prelude::*, rgb};

use super::{
    commands::ToggleLogs,
    components::{icon, icon_button, tooltip},
    text_view::{DEBOUNCE, Syntax, TextView, copy_button},
    theme,
};
use crate::{
    assets::Icon,
    k8s::{Cluster, ObjectRef},
};

pub struct Logs {
    target: Option<(Cluster, ObjectRef)>,
    text: Entity<TextView>,
}

impl Logs {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            target: None,
            text: cx.new(|_| TextView::new(Syntax::Logs)),
        }
    }

    pub fn text(&self) -> &Entity<TextView> {
        &self.text
    }

    /// Shows the logs of `object`, unless they are already shown.
    pub fn show_object(&mut self, cluster: Cluster, object: ObjectRef, cx: &mut Context<Self>) {
        if self
            .target
            .as_ref()
            .is_none_or(|(_, shown)| *shown != object)
        {
            self.target = Some((cluster, object));
            self.load(DEBOUNCE, cx);
        }
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        self.text.update(cx, TextView::clear);
        cx.notify();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(Duration::ZERO, cx);
    }

    fn load(&mut self, delay: Duration, cx: &mut Context<Self>) {
        cx.notify();
        let Some((cluster, object)) = self.target.clone() else {
            return;
        };
        let fetch = async move { cluster.logs(&object).await };
        self.text.update(cx, |text, cx| text.load(delay, fetch, cx));
    }
}

impl Render for Logs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self
            .target
            .as_ref()
            .map_or_else(SharedString::default, |(_, object)| {
                object.name.clone().into()
            });
        let header = div()
            .flex_none()
            .h(theme::scaled(30.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(icon(Icon::Logs, theme::ACCENT))
            .child("Logs")
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme::MUTED))
                    .child(title),
            )
            .child(copy_button(&self.text, cx))
            .child(
                icon_button("collapse", Icon::ChevronDown, theme::MUTED)
                    .tooltip(tooltip("Hide logs", "l"))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(ToggleLogs.boxed_clone(), cx);
                    }),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(div().flex_1().min_h_0().child(self.text.clone()))
    }
}
