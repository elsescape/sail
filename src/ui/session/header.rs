//! The line above the panes: which cluster and namespace are shown.

use gpui::{div, prelude::*, rgb};

use super::{Connection, Session};
use crate::{
    assets::Icon,
    ui::{components::icon, resource_style::cluster_color, theme},
};

impl Session {
    pub(super) fn render_header(&self) -> impl IntoElement + use<> {
        let field = |glyph: Icon, color: u32, value: String| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .child(icon(glyph, color))
                .child(div().min_w_0().truncate().child(value))
        };
        let namespace = self.view.query.namespace.as_deref().unwrap_or("all");
        let (status, status_icon, color) = match (&self.connection, &self.error) {
            (Connection::Connecting, _) => ("connecting", Icon::Loader, theme::YELLOW),
            (Connection::Failed(_), _) | (_, Some(_)) => ("error", Icon::Alert, theme::RED),
            _ if self.loading => ("loading", Icon::Loader, theme::YELLOW),
            _ => ("live", Icon::Wheel, theme::GREEN),
        };
        div()
            .flex_none()
            .h(theme::scaled(32.))
            .px_3()
            .flex()
            .items_center()
            .gap_5()
            .bg(rgb(theme::BACKGROUND))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(field(
                Icon::Wheel,
                cluster_color(&self.context),
                self.context.clone(),
            ))
            .child(field(Icon::Folder, theme::PINK, namespace.to_string()))
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_color(rgb(color))
                    .child(icon(status_icon, color))
                    .child(status),
            )
    }
}
