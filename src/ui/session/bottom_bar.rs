//! The tabs and buttons of the bottom pane.

use gpui::{ClickEvent, Context, SharedString, div, prelude::*, rgb};

use super::{Session, bottom::BottomTab, shells::Target};
use crate::{
    assets::Icon,
    ui::{
        components::{icon, icon_button, key_hint, tab, tooltip, zoom_button},
        manifest::Mode,
        text_view::{copy_button, fold_button},
        theme,
    },
};

impl Session {
    /// The tabs and buttons of the pane, which is all there is of it while it is collapsed.
    pub(super) fn render_bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let visible = self.visible_tab();
        let manifest = self.manifest.read(cx);
        let editor_title = manifest.editor_title(cx);
        let is_editing = editor_title.is_some();
        let logs = self.view.resource.has_logs().then(|| {
            tab(
                "logs-tab",
                Icon::Logs,
                "Logs".into(),
                visible == Some(BottomTab::Logs),
            )
            .flex_none()
            .tooltip(tooltip("Logs", "l"))
            .child(key_hint("l"))
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.show_tab(BottomTab::Logs, cx);
                this.focus_bottom(window, cx);
                this.pin_bottom();
            }))
        });
        let modes = Mode::of(&self.view.resource);
        // While editing, that is all there is to do.
        let modes = if is_editing { &modes[..1] } else { modes };
        let manifests: Vec<_> = modes
            .iter()
            .map(|&mode| {
                let (glyph, label) = if is_editing {
                    (Icon::Edit, "Edit")
                } else {
                    (mode.icon(), mode.label())
                };
                let selected = self.has_manifest(mode, cx);
                tab(mode.label(), glyph, label.into(), selected)
                    .flex_none()
                    .tooltip(tooltip(label, if is_editing { "" } else { mode.keys() }))
                    .when(!is_editing, |tab| tab.child(key_hint(mode.keys())))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.show_manifest(mode, cx);
                        this.focus_bottom(window, cx);
                        this.pin_bottom();
                    }))
            })
            .collect();
        let shells = self.shells.iter().map(|shell| {
            let id = shell.terminal.entity_id();
            let (glyph, name, title) = match &shell.target {
                Target::Pod { object, attached } => {
                    let namespace = object.namespace.as_deref().unwrap_or_default();
                    let pod = &object.name;
                    let what = if *attached { "Attached to" } else { "Shell in" };
                    let title = match &object.container {
                        Some(container) => format!("{what} {namespace}/{pod}/{container}"),
                        None => format!("{what} {namespace}/{pod}"),
                    };
                    let glyph = if *attached {
                        Icon::Play
                    } else {
                        Icon::Terminal
                    };
                    (glyph, object.short_name().to_string(), title)
                }
                Target::Local => (
                    Icon::Terminal,
                    "Terminal".into(),
                    format!(
                        "Your shell, where kubectl uses {}. Read-only mode does not limit it.",
                        self.context
                    ),
                ),
            };
            tab(
                ("shell-tab", id),
                glyph,
                SharedString::from(name),
                visible == Some(BottomTab::Shell(id)),
            )
            .tooltip(tooltip(title, ""))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.show_shell(id, window, cx);
                this.pin_bottom();
            }))
            .child(
                icon_button("close-shell", Icon::Close, theme::colors().muted)
                    .size(theme::scaled(18.))
                    .tooltip(tooltip("End this shell", ""))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_shell(id, window, cx);
                    })),
            )
        });
        let forwards = (!self.forwards.is_empty()).then(|| {
            tab(
                "forwards-tab",
                Icon::Cable,
                format!("Forwards {}", self.forwards.len()).into(),
                visible == Some(BottomTab::Forwards),
            )
            .flex_none()
            .tooltip(tooltip("Forwarded ports", "f"))
            .child(key_hint("f"))
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.show_tab(BottomTab::Forwards, cx);
                this.focus_bottom(window, cx);
                this.pin_bottom();
            }))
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
            .bg(rgb(theme::colors().panel))
            .border_color(rgb(theme::colors().border))
            .children(logs)
            .children(manifests)
            .children(shells)
            .children(forwards);
        // Always there, as it is what to reach for once the cluster asks to log in again.
        let terminal = icon_button("open-terminal", Icon::Terminal, theme::colors().muted)
            .tooltip(tooltip("Open terminal", "⌃~"))
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_local_terminal(window, cx);
                this.pin_bottom();
            }));
        let Some(visible) = visible else {
            return bar
                .border_t_1()
                .cursor_pointer()
                .hover(|bar| bar.bg(rgb(theme::colors().hover)))
                .on_click(cx.listener(|this, _, window, cx| this.reopen_bottom(window, cx)))
                .child(div().flex_1())
                .child(terminal)
                .child(icon(Icon::ChevronUp, theme::colors().muted).mr_1());
        };
        let title = match visible {
            BottomTab::Logs => Some(self.logs.read(cx).title()),
            BottomTab::Manifest => editor_title,
            BottomTab::Shell(_) | BottomTab::Forwards => None,
        };
        let status = (visible == BottomTab::Logs)
            .then(|| self.logs.read(cx).status(cx))
            .flatten();
        let buttons = (visible == BottomTab::Manifest)
            .then(|| self.manifest.read(cx).editor_buttons())
            .flatten();
        let text = self.bottom_text(cx);
        let fold = text.as_ref().and_then(|text| fold_button(text, cx));
        let copy = text.map(|text| copy_button(&text, cx));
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
                    .gap_2()
                    .text_color(rgb(theme::colors().muted))
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        if event.click_count() == 2 {
                            cx.stop_propagation();
                            this.toggle_zoomed_bottom(window, cx);
                        }
                    }))
                    .children(title.map(|title| {
                        div()
                            .truncate()
                            .font_family(theme::mono())
                            .text_size(theme::scaled(theme::mono_size()))
                            .child(title)
                    }))
                    .children(status.map(|(status, color)| {
                        div().flex_none().text_color(rgb(color)).child(status)
                    })),
            )
            .children(buttons)
            .children(fold)
            .children(copy)
            .child(terminal)
            .child(zoom_button(self.has_zoomed_bottom()).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.toggle_zoomed_bottom(window, cx);
                },
            )))
            .child(
                icon_button("collapse", Icon::ChevronDown, theme::colors().muted)
                    .tooltip(tooltip("Collapse", ""))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.collapse_bottom(cx);
                    })),
            )
    }
}
