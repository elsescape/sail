//! The three panes: which is focused, and how wide they are.

use gpui::{Context, DragMoveEvent, Empty, EntityId, Window, div, prelude::*, px, rgb};

use super::Session;
use crate::{
    k8s::CATALOG,
    settings::{self, Layout},
    ui::{detail::Mode, theme},
};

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
            Pane::Explorer => self.explorer_shown = true,
            Pane::Table => {}
            Pane::Detail => self.detail_shown = true,
        }
        self.pane = pane;
        cx.notify();
    }

    pub(super) fn cycle_pane(&mut self, step: usize, cx: &mut Context<Self>) {
        let panes: Vec<_> = [
            (Pane::Explorer, self.explorer_shown),
            (Pane::Table, true),
            (Pane::Detail, self.detail_shown),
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
        self.detail_shown = true;
        self.detail
            .update(cx, |detail, cx| detail.set_mode(mode, cx));
        cx.notify();
    }

    /// Shrinks the side panes as needed to leave room for the table in a window this wide.
    pub(super) fn fit(&self, layout: Layout, window_width: f32) -> Layout {
        let limit = |width: f32, reserved: f32| {
            let most = (window_width - reserved - MIN_PANE_WIDTH).max(MIN_PANE_WIDTH);
            width.clamp(MIN_PANE_WIDTH, most)
        };
        let least_detail = if self.detail_shown {
            MIN_PANE_WIDTH
        } else {
            0.0
        };
        let explorer_width = limit(layout.explorer_width, least_detail);
        let explorer = if self.explorer_shown {
            explorer_width
        } else {
            0.0
        };
        Layout {
            explorer_width,
            detail_width: limit(layout.detail_width, explorer),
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
        let x = event.event.position.x;
        let mut layout = settings::layout(cx);
        match drag.divider {
            Divider::Explorer => layout.explorer_width = (x - event.bounds.left()).into(),
            Divider::Detail => layout.detail_width = (event.bounds.right() - x).into(),
        }
        let layout = self.fit(layout, event.bounds.size.width.into());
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
