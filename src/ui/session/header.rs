//! The line above the panes: which cluster and namespace are shown.

use gpui::{Action, App, div, prelude::*, rgb};

use super::{Connection, Session};
use crate::{
    assets::Icon,
    k8s,
    ui::{
        commands::{
            AllNamespaces, ConnectThrough, OpenFavoriteNamespace, OpenTerminal, SwitchContext,
            SwitchNamespace, ToggleDetail, ToggleExplorer, ToggleReadOnly,
        },
        components::{icon, icon_button, tooltip},
        resource_style::cluster_color,
        theme,
    },
};

impl Session {
    /// The namespaces that have a key of their own.
    fn render_favorites(&self) -> impl IntoElement + use<> {
        let current = self.view.query.namespace.as_deref();
        let all: Box<dyn Action> = AllNamespaces.boxed_clone();
        let favorites = self.favorites.iter().enumerate().map(|(ix, name)| {
            let action: Box<dyn Action> = Box::new(OpenFavoriteNamespace(ix));
            (ix + 1, name.clone(), current == Some(name), action)
        });
        let chips = std::iter::once((0, "all".to_string(), current.is_none(), all))
            .chain(favorites)
            .map(|(key, name, is_current, action)| {
                let color = if is_current {
                    theme::colors().text
                } else {
                    theme::colors().muted
                };
                div()
                    .id(("favorite", key))
                    .flex_none()
                    .h(theme::scaled(22.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(theme::scaled(11.))
                    .font_family(theme::mono())
                    .hover(|chip| chip.bg(rgb(theme::colors().hover)))
                    .on_click(move |_, window, cx| {
                        window.dispatch_action(action.boxed_clone(), cx);
                    })
                    .child(
                        div()
                            .text_color(rgb(theme::colors().accent))
                            .child(key.to_string()),
                    )
                    .child(div().text_color(rgb(color)).child(name))
            });
        div()
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .when(self.view.resource.namespaced, |list| list.children(chips))
    }

    /// The SSH host that the cluster is reached through, if any, which also changes it.
    fn render_jump_host(&self) -> Option<impl IntoElement + use<>> {
        let host = k8s::tunnel::host(&self.context)?;
        let color = theme::colors().muted;
        Some(
            div()
                .id("jump-host")
                .flex_none()
                .h(theme::scaled(22.))
                .px_2()
                .flex()
                .items_center()
                .gap_1()
                .rounded_md()
                .cursor_pointer()
                .text_size(theme::scaled(11.))
                .text_color(rgb(color))
                .hover(|chip| chip.bg(rgb(theme::colors().hover)))
                .tooltip(tooltip(
                    "Reached through this SSH host; click to change",
                    "",
                ))
                .on_click(|_, window, cx| {
                    window.dispatch_action(ConnectThrough.boxed_clone(), cx);
                })
                .child(icon(Icon::Cable, color))
                .child(
                    div()
                        .font_family(theme::mono())
                        .child(format!("via {host}")),
                ),
        )
    }

    /// Whether the cluster may be changed, which also switches it.
    fn render_access(&self, cx: &App) -> impl IntoElement + use<> {
        let read_only = self.is_read_only(cx);
        let (glyph, label, color, tip) = if read_only {
            (
                Icon::Lock,
                "Read-only",
                theme::colors().muted,
                "Changes are blocked; click to allow them",
            )
        } else {
            (
                Icon::LockOpen,
                "Read-write",
                theme::colors().orange,
                "Changes are allowed; click to block them",
            )
        };
        div()
            .id("access")
            .flex_none()
            .h(theme::scaled(22.))
            .px_2()
            .mr_1()
            .flex()
            .items_center()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(rgb(if read_only {
                theme::colors().border
            } else {
                theme::colors().orange
            }))
            .cursor_pointer()
            .text_size(theme::scaled(11.))
            .text_color(rgb(color))
            .hover(|badge| badge.bg(rgb(theme::colors().hover)))
            .tooltip(tooltip(tip, ""))
            .on_click(|_, window, cx| window.dispatch_action(ToggleReadOnly.boxed_clone(), cx))
            .child(icon(glyph, color))
            .child(label)
    }

    pub(super) fn render_header(&self, cx: &App) -> impl IntoElement + use<> {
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
                .hover(|field| field.bg(rgb(theme::colors().hover)))
                .active(|field| field.bg(rgb(theme::colors().border)))
                .tooltip(tooltip(label, keys))
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
                .child(icon(glyph, color))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(theme::mono())
                        .text_size(theme::scaled(theme::mono_size()))
                        .child(value),
                )
                .child(icon(Icon::ChevronDown, theme::colors().muted).size(theme::scaled(12.)))
        };
        let toggle = |id: &'static str,
                      glyph: Icon,
                      (label, keys): (&'static str, &'static str),
                      action: Box<dyn Action>| {
            icon_button(id, glyph, theme::colors().muted)
                .tooltip(tooltip(label, keys))
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
        };
        let namespace = self.view.query.namespace.as_deref().unwrap_or("all");
        // Nothing while all is well, which is most of the time.
        let status = match (&self.connection, &self.error) {
            (Connection::Idle | Connection::Connecting, _) => {
                Some(("connecting", Icon::Loader, theme::colors().yellow))
            }
            (Connection::Failed(_), _) | (_, Some(_)) => {
                Some(("error", Icon::Alert, theme::colors().red))
            }
            _ if self.loading => Some(("loading", Icon::Loader, theme::colors().yellow)),
            _ => None,
        };
        div()
            .flex_none()
            .h(theme::scaled(32.))
            // The icons in the buttons at both ends are inset already.
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .bg(rgb(theme::colors().background))
            .border_b_1()
            .border_color(rgb(theme::colors().border))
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
                ("Switch cluster", ":ctx"),
                SwitchContext.boxed_clone(),
            ))
            .children(self.render_jump_host())
            .child(field(
                "namespace",
                Icon::Folder,
                theme::colors().pink,
                namespace.to_string(),
                ("Switch namespace", "⌘N"),
                SwitchNamespace.boxed_clone(),
            ))
            .child(self.render_favorites())
            .children(status.map(|(status, status_icon, color)| {
                div()
                    .flex_none()
                    .pr_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(rgb(color))
                    .child(icon(status_icon, color))
                    .child(status)
            }))
            .child(self.render_access(cx))
            // Beside what says the cluster failed, as logging in again is what it is most for.
            .child(toggle(
                "open-terminal",
                Icon::Terminal,
                ("Open terminal", "⌃~"),
                OpenTerminal.boxed_clone(),
            ))
            .child(toggle(
                "toggle-detail",
                Icon::PanelRight,
                ("Collapse or expand details", "⌘I"),
                ToggleDetail.boxed_clone(),
            ))
    }
}
