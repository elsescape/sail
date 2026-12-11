//! The logs below the table: collapsed to a bar, open, or covering the other panes.

use gpui::{Context, div, prelude::*, rgb};

use super::{Pane, Session};
use crate::{
    assets::Icon,
    ui::{
        components::{icon, tooltip},
        theme,
    },
};

const COLLAPSED_GROUP: &str = "collapsed-logs";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LogsSize {
    Collapsed,
    Open,
    Zoomed,
}

impl Session {
    /// Whether the logs are on screen.
    pub(super) fn has_logs_pane(&self) -> bool {
        self.logs_size != LogsSize::Collapsed && self.view.resource.has_logs()
    }

    /// Whether there could be logs, but they are collapsed.
    pub(super) fn has_collapsed_logs(&self) -> bool {
        self.logs_size == LogsSize::Collapsed && self.view.resource.has_logs()
    }

    /// Whether the logs cover the other panes.
    pub(super) fn has_zoomed_logs(&self) -> bool {
        self.logs_size == LogsSize::Zoomed && self.view.resource.has_logs()
    }

    pub(super) fn toggle_logs(&mut self, cx: &mut Context<Self>) {
        if self.has_collapsed_logs() {
            self.resize_logs(LogsSize::Open, cx);
        } else if self.has_logs_pane() {
            self.resize_logs(LogsSize::Collapsed, cx);
            self.focus_pane(Pane::Table, cx);
        }
    }

    pub(super) fn toggle_zoomed_logs(&mut self, cx: &mut Context<Self>) {
        if self.has_zoomed_logs() {
            self.focus_pane(Pane::Table, cx);
        } else if self.view.resource.has_logs() {
            self.resize_logs(LogsSize::Zoomed, cx);
            self.focus_pane(Pane::Logs, cx);
        }
    }

    pub(super) fn unzoom_logs(&mut self, cx: &mut Context<Self>) {
        if self.logs_size == LogsSize::Zoomed {
            self.resize_logs(LogsSize::Open, cx);
        }
    }

    fn resize_logs(&mut self, size: LogsSize, cx: &mut Context<Self>) {
        self.logs_size = size;
        self.logs.update(cx, |logs, cx| {
            logs.set_zoomed(size == LogsSize::Zoomed, cx);
        });
        // Logs are only loaded while they are on screen.
        self.update_detail(cx);
        cx.notify();
    }

    pub(super) fn render_logs(
        &self,
        height: Option<f32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("logs")
            .map(|pane| match height {
                Some(height) => pane.flex_none().h(theme::scaled(height)),
                None => pane.flex_1().min_h_0(),
            })
            .w_full()
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(self.pane_color(Pane::Logs))
            .on_click(cx.listener(|this, _, _, cx| this.focus_pane(Pane::Logs, cx)))
            .child(self.logs.clone())
    }

    /// The bar that stands in for the logs while they are hidden.
    pub(super) fn render_collapsed_logs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("collapsed-logs")
            .group(COLLAPSED_GROUP)
            .flex_none()
            .h(theme::scaled(28.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .bg(rgb(theme::PANEL))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .text_color(rgb(theme::MUTED))
            .cursor_pointer()
            .hover(|bar| bar.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT)))
            .tooltip(tooltip("Show logs", "l"))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_logs(cx)))
            .child(icon(Icon::Logs, theme::MUTED))
            .child("Logs")
            .child(div().flex_1())
            .child(
                icon(Icon::ChevronUp, theme::MUTED)
                    .group_hover(COLLAPSED_GROUP, |glyph| glyph.text_color(rgb(theme::TEXT))),
            )
    }
}
