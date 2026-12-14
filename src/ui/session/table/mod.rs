//! The middle pane: the rows of the current view.

mod layout;
mod notice;
mod style;

use std::ops::Range;

use gpui::{
    Action, Context, Div, MouseButton, MouseDownEvent, SharedString, div, prelude::*, rgb,
    uniform_list,
};

use self::style::{cell_color, row_color};
pub(super) use self::{layout::column_widths, style::is_faulty};
use super::{Connection, Pane, Session, View};
use crate::{
    assets::Icon,
    ui::{
        commands::{OpenTerminal, Refresh},
        components::{icon, zoom_button},
        resource_style::resource_icon,
        theme,
    },
};

fn row_height() -> f32 {
    24.0 * theme::mono_scale()
}

/// A message above the rows.
fn banner(glyph: Icon, color: u32, text: SharedString) -> Div {
    div()
        .flex_none()
        .px(theme::scaled(theme::GUTTER))
        .py_1()
        .flex()
        .items_center()
        .gap_2()
        .text_color(rgb(color))
        .child(icon(glyph, color))
        // What the cluster said.
        .child(
            div()
                .min_w_0()
                .font_family(theme::mono())
                .text_size(theme::scaled(theme::mono_size()))
                .child(text),
        )
}

impl Session {
    pub(super) fn render_table(
        &self,
        filtering: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let show_filter = filtering || !self.filter.read(cx).text().is_empty();
        div()
            .id("table")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::colors().background))
            .border_1()
            .border_color(self.pane_color(Pane::Table))
            .on_click(cx.listener(|this, _, _, cx| this.focus_pane(Pane::Table, cx)))
            .child(self.render_title(cx))
            .when(show_filter, |pane| {
                pane.child(
                    div()
                        .flex_none()
                        .h(theme::scaled(theme::BAR_HEIGHT))
                        .px(theme::scaled(theme::GUTTER))
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(rgb(theme::colors().elevated))
                        .child(icon(Icon::Search, theme::colors().accent))
                        // As large as the rows that it matches.
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(theme::scaled(theme::mono_size()))
                                .child(self.filter.clone()),
                        ),
                )
            })
            .children(
                self.error
                    .clone()
                    .map(|error| banner(Icon::Alert, theme::colors().red, error)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_body(cx))
                    .children(self.render_notice(cx)),
            )
    }

    /// The k9s-style title, such as `Pods(kube-system)[4]`.
    fn render_title(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let View {
            resource,
            query,
            origin,
        } = &self.view;
        let (glyph, color) = resource_icon(resource);
        let scope = if resource.namespaced {
            let namespace = query.namespace.as_deref().unwrap_or("all");
            format!("({namespace})")
        } else {
            String::new()
        };
        let total = self.table.rows.len();
        let count = if self.visible.len() == total {
            format!("[{total}]")
        } else {
            format!("[{}/{total}]", self.visible.len())
        };
        div()
            .flex_none()
            .h(theme::scaled(theme::BAR_HEIGHT))
            .px(theme::scaled(theme::GUTTER))
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(rgb(theme::colors().border))
            .font_family(theme::mono())
            .text_size(theme::scaled(theme::mono_size()))
            .child(icon(glyph, color))
            .child(
                div()
                    .flex()
                    .child(
                        div()
                            .text_color(rgb(theme::colors().accent))
                            .child(resource.plural.clone()),
                    )
                    .child(div().child(scope))
                    .child(div().text_color(rgb(theme::colors().yellow)).child(count)),
            )
            .when(self.faults_only, |title| {
                title
                    .child(icon(Icon::Alert, theme::colors().yellow))
                    .child(
                        div()
                            .text_color(rgb(theme::colors().yellow))
                            .child("only faults"),
                    )
            })
            .children(
                Some(self.count_marked())
                    .filter(|&count| count > 0)
                    .map(|count| {
                        div()
                            .flex_none()
                            .text_color(rgb(theme::colors().purple))
                            .child(format!("{count} marked"))
                    }),
            )
            .children(origin.clone().map(|origin| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme::colors().muted))
                    .child(format!("of {origin}"))
            }))
            .child(div().flex_1())
            .child(
                zoom_button(self.zoomed == Some(Pane::Table)).on_click(cx.listener(
                    |this, _, _, cx| {
                        cx.stop_propagation();
                        this.focus_pane(Pane::Table, cx);
                        this.toggle_zoomed(Pane::Table, cx);
                    },
                )),
            )
    }

    /// What to do when the cluster cannot be reached: often, log in again.
    fn render_recovery() -> impl IntoElement {
        let button = |id: &'static str, glyph: Icon, label: &'static str, keys: &'static str| {
            div()
                .id(id)
                .h(theme::scaled(28.))
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .border_1()
                .border_color(rgb(theme::colors().border))
                .text_color(rgb(theme::colors().text))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme::colors().hover)))
                .active(|button| button.bg(rgb(theme::colors().border)))
                .child(icon(glyph, theme::colors().muted))
                .child(label)
                .child(div().text_color(rgb(theme::colors().muted)).child(keys))
        };
        div()
            .px(theme::scaled(theme::GUTTER))
            .flex()
            .gap_2()
            .child(
                button("open-terminal", Icon::Terminal, "Open terminal", "⌃~").on_click(
                    |_, window, cx| window.dispatch_action(OpenTerminal.boxed_clone(), cx),
                ),
            )
            .child(
                button("retry", Icon::Refresh, "Retry", "⌘R")
                    .on_click(|_, window, cx| window.dispatch_action(Refresh.boxed_clone(), cx)),
            )
    }

    fn render_body(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let message = |text: SharedString, color: u32| {
            div()
                .size_full()
                .p(theme::scaled(theme::GUTTER))
                .map(|message| {
                    if color == theme::colors().muted {
                        message.flex().items_center().justify_center()
                    } else {
                        // What went wrong, in the words of the cluster.
                        message
                            .font_family(theme::mono())
                            .text_size(theme::scaled(theme::mono_size()))
                    }
                })
                .text_color(rgb(color))
                .child(text)
                .into_any_element()
        };
        match &self.connection {
            Connection::Idle | Connection::Connecting => {
                return message(
                    format!("Connecting to {}…", self.context).into(),
                    theme::colors().muted,
                );
            }
            Connection::Failed(error) => {
                return div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .child(message(error.clone(), theme::colors().red)),
                    )
                    .child(Self::render_recovery())
                    .into_any_element();
            }
            Connection::Ready(_) => {}
        }
        if self.loading {
            return message("Loading…".into(), theme::colors().muted);
        }
        if self.visible.is_empty() {
            // The error is already shown above.
            let text = if self.error.is_some() {
                ""
            } else if self.table.rows.is_empty() {
                "No resources found"
            } else {
                "No rows match the filter"
            };
            return message(text.into(), theme::colors().muted);
        }

        let columns = self.shown_columns();
        let columns_width: f32 = columns.iter().map(|&ix| self.column_widths[ix]).sum();
        let width = columns_width + 2.0 * theme::GUTTER;
        let rows = uniform_list(
            "rows",
            self.visible.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                let columns = this.shown_columns();
                range
                    .map(|position| this.render_row(position, &columns, cx))
                    .collect()
            }),
        )
        .track_scroll(&self.table_scroll)
        .flex_1()
        .min_h_0()
        .w_full();

        div()
            .id("table-scroll")
            .size_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .font_family(theme::mono())
            .text_size(theme::scaled(theme::mono_size()))
            .child(
                div()
                    .h_full()
                    .min_w_full()
                    .w(theme::scaled(width))
                    .flex()
                    .flex_col()
                    .child(self.render_column_names(&columns, cx))
                    .child(rows),
            )
            .into_any_element()
    }

    fn shown_columns(&self) -> Vec<usize> {
        (0..self.table.columns.len())
            .filter(|&ix| self.wide || !self.table.columns[ix].wide)
            .collect()
    }

    fn render_column_names(
        &self,
        columns: &[usize],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .flex_none()
            .h(theme::scaled(row_height()))
            .px(theme::scaled(theme::GUTTER))
            .flex()
            .items_center()
            .text_color(rgb(theme::colors().muted))
            .children(columns.iter().map(|&ix| {
                let name = self.table.columns[ix].name.clone();
                let arrow = match &self.sort {
                    Some(sort) if sort.column == name && sort.descending => " ↓",
                    Some(sort) if sort.column == name => " ↑",
                    _ => "",
                };
                div()
                    .id(("column", ix))
                    .flex_none()
                    .w(theme::scaled(self.column_widths[ix]))
                    .truncate()
                    .cursor_pointer()
                    .hover(|column| column.text_color(rgb(theme::colors().text)))
                    .child(format!("{name}{arrow}"))
                    .on_click(cx.listener(move |this, _, _, cx| this.sort_by(&name, cx)))
            }))
    }

    fn render_row(
        &self,
        position: usize,
        columns: &[usize],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let row = &self.table.rows[self.visible[position]];
        let is_marked = self.is_marked(position);
        let background = match (position == self.selected, self.pane) {
            (true, Pane::Table) => Some(theme::colors().selected),
            (true, _) => Some(theme::colors().selected_inactive),
            (false, _) if is_marked => Some(theme::colors().marked),
            (false, _) => None,
        };
        let health = row_color(&self.table, row);
        div()
            .id(position)
            .relative()
            .h(theme::scaled(row_height()))
            .w_full()
            .px(theme::scaled(theme::GUTTER))
            .flex()
            .items_center()
            .cursor_default()
            .when(background.is_none(), |row| {
                row.hover(|row| row.bg(rgb(theme::colors().hover)))
            })
            .when_some(background, |row, color| row.bg(rgb(color)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    this.open_row_menu(position, event.position, cx);
                }),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.focus_pane(Pane::Table, cx);
                this.select(position, cx);
                let modifiers = event.modifiers();
                if modifiers.platform {
                    this.toggle_mark(cx);
                } else if modifiers.shift {
                    this.mark_range(cx);
                } else if event.click_count() == 2 {
                    this.open_selected(cx);
                }
            }))
            .children(is_marked.then(|| {
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .h_full()
                    .w(theme::scaled(3.))
                    .bg(rgb(theme::colors().purple))
            }))
            .children(columns.iter().map(|&ix| {
                let cell = row.cells.get(ix).cloned().unwrap_or_default();
                let color = cell_color(&self.table.columns[ix].name, &cell, health);
                div()
                    .flex_none()
                    .w(theme::scaled(self.column_widths[ix]))
                    .pr_2()
                    .truncate()
                    .text_color(rgb(color))
                    .child(cell)
            }))
    }
}
