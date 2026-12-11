//! The panes: which is focused, and how large they are.

use gpui::{
    Context, DragMoveEvent, Empty, EntityId, Pixels, Point, Size, Window, div, prelude::*, px, rgb,
    size,
};

use super::Session;
use crate::{
    k8s::CATALOG,
    settings::{self, Layout},
    ui::{detail::Mode, theme},
};

const MIN_PANE_WIDTH: f32 = 150.0;
const MIN_PANE_HEIGHT: f32 = 100.0;
/// The height of the tabs, header and hints around the panes.
const CHROME_HEIGHT: f32 = 92.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Explorer,
    Table,
    Logs,
    Detail,
}

#[derive(Clone, Copy)]
pub(super) enum Divider {
    Explorer,
    Logs,
    Detail,
}

/// Carried while a divider is dragged.
pub(super) struct DividerDrag {
    session: EntityId,
    divider: Divider,
}

/// How much room the window has for panes, before zooming.
pub(super) fn panes_size(window: &Window, zoom: f32) -> Size<f32> {
    let window = unzoomed(window.viewport_size(), zoom);
    size(window.width, window.height - CHROME_HEIGHT)
}

fn unzoomed(size: Size<Pixels>, zoom: f32) -> Size<f32> {
    size.map(|length| f32::from(length) / zoom)
}

impl Session {
    pub(super) fn focus_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        match pane {
            Pane::Explorer => self.explorer_shown = true,
            Pane::Table | Pane::Logs => {}
            Pane::Detail => self.detail_shown = true,
        }
        self.pane = pane;
        cx.notify();
    }

    pub(super) fn cycle_pane(&mut self, forward: bool, cx: &mut Context<Self>) {
        let panes: Vec<_> = [
            (Pane::Explorer, self.explorer_shown),
            (Pane::Table, true),
            (Pane::Logs, self.has_logs_pane()),
            (Pane::Detail, self.detail_shown),
        ]
        .into_iter()
        .filter_map(|(pane, shown)| shown.then_some(pane))
        .collect();
        let current = panes.iter().position(|&pane| pane == self.pane);
        let step = if forward { 1 } else { panes.len() - 1 };
        let next = (current.unwrap_or_default() + step) % panes.len();
        self.focus_pane(panes[next], cx);
    }

    /// Moves the cursor of the focused pane.
    pub(super) fn move_by(&mut self, rows: isize, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Explorer => {
                let cursor = self.explorer_cursor.saturating_add_signed(rows);
                self.explorer_cursor = cursor.min(CATALOG.len() - 1);
            }
            Pane::Table => self.select(self.selected.saturating_add_signed(rows), cx),
            Pane::Logs => self.logs.read(cx).text().read(cx).scroll_by(rows, cx),
            Pane::Detail => self.detail.read(cx).text().read(cx).scroll_by(rows, cx),
        }
        cx.notify();
    }

    pub(super) fn move_to(&mut self, row: usize, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Explorer => self.explorer_cursor = row.min(CATALOG.len() - 1),
            Pane::Table => self.select(row, cx),
            Pane::Logs => self.logs.read(cx).text().read(cx).scroll_to(row),
            Pane::Detail => self.detail.read(cx).text().read(cx).scroll_to(row),
        }
        cx.notify();
    }

    pub(super) fn show_detail(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.detail_shown = true;
        self.detail
            .update(cx, |detail, cx| detail.set_mode(mode, cx));
        cx.notify();
    }

    /// Whether the logs pane is on screen.
    pub(super) fn has_logs_pane(&self) -> bool {
        self.logs_shown && self.view.resource.has_logs()
    }

    pub(super) fn toggle_logs(&mut self, cx: &mut Context<Self>) {
        if !self.view.resource.has_logs() {
            return;
        }
        self.logs_shown = !self.logs_shown;
        if self.pane == Pane::Logs {
            self.pane = Pane::Table;
        }
        self.update_detail(cx);
        cx.notify();
    }

    /// Shrinks the panes as needed to leave room for the table. The side panes stay equally wide.
    pub(super) fn fit(&self, layout: Layout, available: Size<f32>) -> Layout {
        let sides = f32::from(u8::from(self.explorer_shown) + u8::from(self.detail_shown));
        let widest = (available.width - MIN_PANE_WIDTH) / sides.max(1.0);
        let tallest = available.height - MIN_PANE_HEIGHT;
        Layout {
            sidebar_width: layout
                .sidebar_width
                .clamp(MIN_PANE_WIDTH, widest.max(MIN_PANE_WIDTH)),
            logs_height: layout
                .logs_height
                .clamp(MIN_PANE_HEIGHT, tallest.max(MIN_PANE_HEIGHT)),
            ..layout
        }
    }

    pub(super) fn drag_divider(
        &mut self,
        event: &DragMoveEvent<DividerDrag>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drag = event.drag(cx);
        if drag.session != cx.entity_id() {
            return;
        }
        let Point { x, y } = event.event.position;
        let mut layout = settings::layout(cx);
        let zoom = layout.zoom;
        let distance = |length: Pixels| f32::from(length) / zoom;
        match drag.divider {
            Divider::Explorer => layout.sidebar_width = distance(x - event.bounds.left()),
            Divider::Logs => layout.logs_height = distance(event.bounds.bottom() - y),
            Divider::Detail => layout.sidebar_width = distance(event.bounds.right() - x),
        }
        let layout = self.fit(layout, unzoomed(event.bounds.size, zoom));
        settings::set_layout(layout, cx);
        cx.notify();
    }

    pub(super) fn render_divider(
        &self,
        divider: Divider,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = match divider {
            Divider::Explorer => "explorer-divider",
            Divider::Logs => "logs-divider",
            Divider::Detail => "detail-divider",
        };
        let drag = DividerDrag {
            session: cx.entity_id(),
            divider,
        };
        div()
            .id(id)
            .flex_none()
            .map(|line| match divider {
                Divider::Explorer | Divider::Detail => line.w(px(4.)).h_full().cursor_col_resize(),
                Divider::Logs => line.h(px(4.)).w_full().cursor_row_resize(),
            })
            .bg(rgb(theme::BORDER))
            .hover(|divider| divider.bg(rgb(theme::ACCENT)))
            .on_drag(drag, |_, _, _, cx| cx.new(|_| Empty))
    }

    pub(super) fn render_logs(
        &self,
        height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("logs")
            .flex_none()
            .h(theme::scaled(height))
            .w_full()
            .bg(rgb(theme::PANEL))
            .border_t_2()
            .border_color(self.pane_color(Pane::Logs))
            .on_click(cx.listener(|this, _, _, cx| this.focus_pane(Pane::Logs, cx)))
            .child(self.logs.clone())
    }

    pub(super) fn render_detail(
        &self,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("detail")
            .flex_none()
            .w(theme::scaled(width))
            .h_full()
            .bg(rgb(theme::PANEL))
            .border_t_2()
            .border_color(self.pane_color(Pane::Detail))
            .on_click(cx.listener(|this, _, _, cx| this.focus_pane(Pane::Detail, cx)))
            .child(self.detail.clone())
    }

    /// The color of a pane's top edge, which marks the focused one.
    pub(super) fn pane_color(&self, pane: Pane) -> gpui::Rgba {
        rgb(if pane == self.pane {
            theme::ACCENT
        } else {
            theme::PANEL
        })
    }
}
