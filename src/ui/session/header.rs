//! The line above the panes: which cluster and namespace are shown.

use gpui::{Action, div, prelude::*, rgb};

use super::{Connection, Session};
use crate::{
    assets::Icon,
    ui::{
        commands::{SwitchContext, SwitchNamespace, ToggleDetail, ToggleExplorer},
        components::{icon, icon_button, tooltip},
        resource_style::cluster_color,
        theme,
    },
};

impl Session {
    pub(super) fn render_header(&self) -> impl IntoElement + use<> {
        let field = |id: &'static str,
                     glyph: Icon,
                     color: u32,
                     value: String,
                     (label, keys): (&'static str, &'static str),
                     action: Box<dyn Action>| {
            div()
                .id(id)
                .h(theme::scaled(22.))
                .px_2()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .rounded_md()
                .cursor_pointer()
                .hover(|field| field.bg(rgb(theme::HOVER)))
                .active(|field| field.bg(rgb(theme::BORDER)))
                .tooltip(tooltip(label, keys))
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
                .child(icon(glyph, color))
                .child(div().min_w_0().truncate().child(value))
                .child(icon(Icon::ChevronDown, theme::MUTED).size(theme::scaled(12.)))
        };
        let toggle = |id: &'static str,
                      glyph: Icon,
                      (label, keys): (&'static str, &'static str),
                      action: Box<dyn Action>| {
            icon_button(id, glyph, theme::MUTED)
                .tooltip(tooltip(label, keys))
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
        };
        let namespace = self.view.query.namespace.as_deref().unwrap_or("all");
        let (status, status_icon, color) = match (&self.connection, &self.error) {
            (Connection::Connecting, _) => ("connecting", Icon::Loader, theme::YELLOW),
            (Connection::Failed(_), _) | (_, Some(_)) => ("error", Icon::Alert, theme::RED),
            _ if self.loading => ("loading", Icon::Loader, theme::YELLOW),
            _ => ("live", Icon::Check, theme::GREEN),
        };
        div()
            .flex_none()
            .h(theme::scaled(32.))
            // The icons in the buttons at both ends are inset already.
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .bg(rgb(theme::BACKGROUND))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(toggle(
                "toggle-explorer",
                Icon::PanelLeft,
                ("Collapse or expand explorer", "⌘B"),
                ToggleExplorer.boxed_clone(),
            ))
            .child(field(
                "context",
                Icon::Wheel,
                cluster_color(&self.context),
                self.context.clone(),
                ("Switch cluster", "⇧C"),
                SwitchContext.boxed_clone(),
            ))
            .child(field(
                "namespace",
                Icon::Folder,
                theme::PINK,
                namespace.to_string(),
                ("Switch namespace", "n"),
                SwitchNamespace.boxed_clone(),
            ))
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .pr_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(rgb(color))
                    .child(icon(status_icon, color))
                    .child(status),
            )
            .child(toggle(
                "toggle-detail",
                Icon::PanelRight,
                ("Collapse or expand details", "⌘I"),
                ToggleDetail.boxed_clone(),
            ))
    }
}
