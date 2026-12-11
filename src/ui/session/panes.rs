//! The three panes: which is focused, and how wide they are.

use gpui::{Context, DragMoveEvent, Empty, EntityId, Window, div, prelude::*, px, rgb};

use super::Session;
use crate::{
    k8s::CATALOG,
    ui::{detail::Mode, theme},
};

pub(super) const EXPLORER_WIDTH: f32 = 210.0;
pub(super) const DETAIL_WIDTH: f32 = 500.0;
const MIN_PANE_WIDTH: f32 = 150.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Explorer,
    Table,
    Detail,
}

#[derive(Clone, Copy)]
pub(super) enum Divider {
    Explorer,
    Detail,
}

/// Carried while a divider is dragged.
pub(super) struct DividerDrag {
    session: EntityId,
    divider: Divider,
}

impl Session {
    pub(super) fn focus_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        match pane {
            Pane::Explorer if self.explorer_width.is_none() => {
                self.explorer_width = Some(EXPLORER_WIDTH);
            }
            Pane::Detail if self.detail_width.is_none() => self.detail_width = Some(DETAIL_WIDTH),
            _ => {}
        }
        self.pane = pane;
        cx.notify();
    }

    pub(super) fn cycle_pane(&mut self, step: usize, cx: &mut Context<Self>) {
        let panes: Vec<_> = [
            (Pane::Explorer, self.explorer_width.is_some()),
            (Pane::Table, true),
            (Pane::Detail, self.detail_width.is_some()),
        ]
        .into_iter()
        .filter_map(|(pane, shown)| shown.then_some(pane))
        .collect();
        let current = panes.iter().position(|&pane| pane == self.pane);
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
            Pane::Detail => self.detail.read(cx).scroll_by(rows),
        }
        cx.notify();
    }

    pub(super) fn move_to(&mut self, row: usize, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Explorer => self.explorer_cursor = row.min(CATALOG.len() - 1),
            Pane::Table => self.select(row, cx),
            Pane::Detail => self.detail.read(cx).scroll_to(row),
        }
        cx.notify();
    }

    pub(super) fn show_detail(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.detail_width.get_or_insert(DETAIL_WIDTH);
        self.detail
            .update(cx, |detail, cx| detail.set_mode(mode, cx));
        cx.notify();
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
        let x = event.event.position.x;
        let max = event.bounds.size.width * 0.7;
        let clamp = |width: gpui::Pixels| Some(width.clamp(px(MIN_PANE_WIDTH), max).into());
        match drag.divider {
            Divider::Explorer => self.explorer_width = clamp(x - event.bounds.left()),
            Divider::Detail => self.detail_width = clamp(event.bounds.right() - x),
        }
        cx.notify();
    }

    pub(super) fn render_divider(
        &self,
        divider: Divider,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = match divider {
            Divider::Explorer => "explorer-divider",
            Divider::Detail => "detail-divider",
        };
        let drag = DividerDrag {
            session: cx.entity_id(),
            divider,
        };
        div()
            .id(id)
            .flex_none()
            .w(px(4.))
            .h_full()
            .bg(rgb(theme::BORDER))
            .cursor_col_resize()
            .hover(|divider| divider.bg(rgb(theme::ACCENT)))
            .on_drag(drag, |_, _, _, cx| cx.new(|_| Empty))
    }

    pub(super) fn render_detail(
        &self,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("detail")
            .flex_none()
            .w(px(width))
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
