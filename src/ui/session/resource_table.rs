//! The middle pane: the rows of the current view.

use std::ops::Range;

use gpui::{Context, SharedString, div, prelude::*, px, rgb, uniform_list};

use super::{Connection, Pane, Session, View};
use crate::{
    k8s::{Row, Table},
    ui::theme,
};

const ROW_HEIGHT: f32 = 24.0;
const CELL_PADDING: f32 = 20.0;
const MAX_COLUMN_CHARS: usize = 70;
/// Room in the header for the sort arrow.
const SORT_ARROW_CHARS: usize = 2;

/// How wide each column has to be to fit its cells.
pub(super) fn column_widths(table: &Table) -> Vec<f32> {
    table
        .columns
        .iter()
        .enumerate()
        .map(|(ix, column)| {
            let widest = table
                .rows
                .iter()
                .filter_map(|row| row.cells.get(ix))
                .map(|cell| cell.chars().count())
                .max()
                .unwrap_or_default();
            let chars = widest
                .max(column.name.chars().count() + SORT_ARROW_CHARS)
                .min(MAX_COLUMN_CHARS);
            chars as f32 * theme::MONO_ADVANCE + CELL_PADDING
        })
        .collect()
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
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::BACKGROUND))
            .border_t_2()
            .border_color(self.pane_color(Pane::Table))
            .on_click(cx.listener(|this, _, _, cx| this.focus_pane(Pane::Table, cx)))
            .child(self.render_title())
            .when(show_filter, |pane| {
                pane.child(
                    div()
                        .flex_none()
                        .h(px(30.))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(rgb(theme::ELEVATED))
                        .child(div().text_color(rgb(theme::ACCENT)).child("/"))
                        .child(self.filter.clone()),
                )
            })
            .children(self.error.clone().map(|error| {
                div()
                    .flex_none()
                    .px_3()
                    .py_1()
                    .text_color(rgb(theme::RED))
                    .child(error)
            }))
            .child(div().flex_1().min_h_0().child(self.render_body(cx)))
    }

    /// The k9s-style title, such as `Pods(kube-system)[4]`.
    fn render_title(&self) -> impl IntoElement + use<> {
        let View {
            resource,
            query,
            origin,
        } = &self.view;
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
            .h(px(30.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .child(
                        div()
                            .text_color(rgb(theme::ACCENT))
                            .child(resource.plural.clone()),
                    )
                    .child(div().child(scope))
                    .child(div().text_color(rgb(theme::YELLOW)).child(count)),
            )
            .children(origin.clone().map(|origin| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme::MUTED))
                    .child(format!("of {origin}"))
            }))
    }

    fn render_body(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let message = |text: SharedString, color: u32| {
            div()
                .p_4()
                .text_color(rgb(color))
                .child(text)
                .into_any_element()
        };
        match &self.connection {
            Connection::Connecting => {
                return message(
                    format!("Connecting to {}…", self.context).into(),
                    theme::MUTED,
                );
            }
            Connection::Failed(error) => {
                return message(format!("{error}\n\nPress r to retry.").into(), theme::RED);
            }
            Connection::Ready(_) => {}
        }
        if self.loading {
            return message("Loading…".into(), theme::MUTED);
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
            return message(text.into(), theme::MUTED);
        }

        let columns = self.shown_columns();
        let width: f32 = columns.iter().map(|&ix| self.column_widths[ix]).sum();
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
            .font_family(theme::MONO)
            .text_size(px(theme::MONO_SIZE))
            .child(
                div()
                    .h_full()
                    .min_w_full()
                    .w(px(width))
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
            .h(px(ROW_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .text_color(rgb(theme::MUTED))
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
                    .w(px(self.column_widths[ix]))
                    .truncate()
                    .cursor_pointer()
                    .hover(|column| column.text_color(rgb(theme::TEXT)))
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
        let background = match (position == self.selected, self.pane) {
            (true, Pane::Table) => Some(theme::SELECTED),
            (true, _) => Some(theme::SELECTED_INACTIVE),
            (false, _) => None,
        };
        div()
            .id(position)
            .h(px(ROW_HEIGHT))
            .w_full()
            .px_2()
            .flex()
            .items_center()
            .text_color(rgb(row_color(&self.table, row)))
            .when(background.is_none(), |row| {
                row.hover(|row| row.bg(rgb(theme::HOVER)))
            })
            .when_some(background, |row, color| row.bg(rgb(color)))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.pane = Pane::Table;
                this.select(position, cx);
                if event.click_count() == 2 {
                    this.open_selected(cx);
                }
            }))
            .children(columns.iter().map(|&ix| {
                div()
                    .flex_none()
                    .w(px(self.column_widths[ix]))
                    .pr_2()
                    .truncate()
                    .child(row.cells.get(ix).cloned().unwrap_or_default())
            }))
    }
}

/// Colors a row by its health, judging by the status and ready columns.
fn row_color(table: &Table, row: &Row) -> u32 {
    let cell = |name| table.column(name).and_then(|ix| row.cells.get(ix));
    let status = ["STATUS", "PHASE", "TYPE"]
        .into_iter()
        .find_map(cell)
        .map_or("", String::as_str);
    match status {
        "Running" | "Ready" | "Active" | "Bound" | "Available" | "Normal" => {
            // Some replicas or containers are not ready yet.
            let ready = cell("READY").and_then(|ready| ready.split_once('/'));
            match ready {
                Some((ready, wanted)) if ready != wanted => theme::YELLOW,
                _ => theme::TEXT,
            }
        }
        "Completed" | "Complete" | "Succeeded" | "Released" => theme::MUTED,
        "Pending" | "ContainerCreating" | "PodInitializing" | "Terminating" | "Warning" => {
            theme::YELLOW
        }
        status
            if [
                "Error",
                "BackOff",
                "Failed",
                "NotReady",
                "Evicted",
                "OOMKilled",
                "Lost",
            ]
            .iter()
            .any(|bad| status.contains(bad)) =>
        {
            theme::RED
        }
        "" => match cell("READY").and_then(|ready| ready.split_once('/')) {
            Some((ready, wanted)) if ready != wanted => theme::YELLOW,
            _ => theme::TEXT,
        },
        _ => theme::TEXT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(columns: &str, cells: &str) -> u32 {
        let json = serde_json::json!({
            "kind": "Table",
            "columnDefinitions": columns.split(' ').map(|name| serde_json::json!({"name": name})).collect::<Vec<_>>(),
            "rows": [{ "cells": cells.split(' ').collect::<Vec<_>>() }],
        });
        let table = Table::parse(&json.to_string(), false).unwrap();
        row_color(&table, &table.rows[0])
    }

    #[test]
    fn colors_rows_by_health() {
        assert_eq!(color("Ready Status", "1/1 Running"), theme::TEXT);
        assert_eq!(color("Ready Status", "0/1 Running"), theme::YELLOW);
        assert_eq!(color("Ready Status", "0/1 CrashLoopBackOff"), theme::RED);
        assert_eq!(color("Ready Status", "0/1 Completed"), theme::MUTED);
        assert_eq!(color("Name Ready", "web 1/3"), theme::YELLOW);
        assert_eq!(color("Name Status", "n1 NotReady"), theme::RED);
        assert_eq!(color("Name Type", "svc ClusterIP"), theme::TEXT);
    }
}
