//! The tabs and buttons of the bottom pane.

use gpui::{ClickEvent, Context, SharedString, div, prelude::*, rgb};

use super::{Session, bottom::BottomTab};
use crate::{
    assets::Icon,
    ui::{
        components::{icon, icon_button, tab, tooltip},
        text_view::copy_button,
        theme,
    },
};

impl Session {
    /// The tabs and buttons of the pane, which is all there is of it while it is collapsed.
    pub(super) fn render_bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let visible = self.visible_tab();
        let selected_shell = match visible {
            Some(BottomTab::Shell(ix)) => Some(ix),
            _ => None,
        };
        let logs = self.view.resource.has_logs().then(|| {
            tab("logs-tab", Icon::Logs, "Logs".into(), self.has_logs_pane())
                .tooltip(tooltip("Logs", "l"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_logs(cx);
                    this.focus_bottom(window, cx);
                }))
        });
        let shells = self.shells.iter().enumerate().map(|(ix, shell)| {
            let id = shell.terminal.entity_id();
            let name = SharedString::from(shell.object.short_name().to_string());
            let namespace = shell.object.namespace.as_deref().unwrap_or_default();
            let pod = &shell.object.name;
            let title = match &shell.object.container {
                Some(container) => format!("Shell in {namespace}/{pod}/{container}"),
                None => format!("Shell in {namespace}/{pod}"),
            };
            tab(
                ("shell-tab", id),
                Icon::Terminal,
                name,
                selected_shell == Some(ix),
            )
            .tooltip(tooltip(title, ""))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.show_shell(id, window, cx);
            }))
            .child(
                icon_button("close-shell", Icon::Close, theme::MUTED)
                    .size(theme::scaled(18.))
                    .tooltip(tooltip("End this shell", ""))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_shell(id, window, cx);
                    })),
            )
        });
        let bar = div()
            .id("bottom-bar")
            .flex_none()
            .h(theme::scaled(theme::BAR_HEIGHT))
            .pl(theme::scaled(theme::TAB_GUTTER))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .bg(rgb(theme::PANEL))
            .border_color(rgb(theme::BORDER))
            .children(logs)
            .children(shells);
        if visible.is_none() {
            return bar
                .border_t_1()
                .cursor_pointer()
                .hover(|bar| bar.bg(rgb(theme::HOVER)))
                .on_click(cx.listener(|this, _, window, cx| this.reopen_bottom(window, cx)))
                .child(div().flex_1())
                .child(icon(Icon::ChevronUp, theme::MUTED).mr_1());
        }
        let (zoom_icon, zoom_label) = if self.has_zoomed_bottom() {
            (Icon::Minimize, "Restore")
        } else {
            (Icon::Maximize, "Fill the window")
        };
        let logs = self.logs.read(cx);
        let (title, logs_text) = (logs.title(), logs.text().clone());
        let has_logs = self.has_logs_pane();
        bar.border_b_1()
            .child(
                div()
                    .id("bottom-title")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px_2()
                    .flex()
                    .items_center()
                    .text_color(rgb(theme::MUTED))
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        if event.click_count() == 2 {
                            cx.stop_propagation();
                            this.toggle_zoomed_bottom(window, cx);
                        }
                    }))
                    .when(has_logs, |bar| bar.child(div().truncate().child(title))),
            )
            .when(has_logs, |bar| bar.child(copy_button(&logs_text, cx)))
            .child(
                icon_button("zoom", zoom_icon, theme::MUTED)
                    .tooltip(tooltip(zoom_label, ""))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_zoomed_bottom(window, cx);
                    })),
            )
            .child(
                icon_button("collapse", Icon::ChevronDown, theme::MUTED)
                    .tooltip(tooltip("Collapse", ""))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.collapse_bottom(cx);
                    })),
            )
    }
}
