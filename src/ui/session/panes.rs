//! The panes: which is focused, and how large they are.

use gpui::{
    App, ClickEvent, Context, DragMoveEvent, Empty, EntityId, Hsla, Pixels, Point, Size, Window,
    deferred, div, prelude::*, px, rgb, size, transparent_black,
};

use super::Session;
use crate::{
    assets::Icon,
    k8s::CATALOG,
    settings::{self, Layout},
    ui::{
        components::{icon, tooltip},
        detail::Mode,
        theme,
    },
};

const MIN_PANE_WIDTH: f32 = 150.0;
const MIN_PANE_HEIGHT: f32 = 100.0;
/// The height of the tabs, header and hints around the panes.
const CHROME_HEIGHT: f32 = 96.0;
const COLLAPSED_LOGS_GROUP: &str = "collapsed-logs";
const DIVIDER_GROUP: &str = "divider";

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

/// Gives the pane beside `divider` the size they have at first.
fn reset_size(divider: Divider, cx: &mut App) {
    let mut layout = settings::layout(cx);
    let normal = Layout::default();
    match divider {
        Divider::Explorer => layout.left_width = normal.left_width,
        Divider::Detail => layout.right_width = normal.right_width,
        Divider::Logs => layout.logs_height = normal.logs_height,
    }
    settings::set_layout(layout, cx);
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

    /// Whether there could be logs, but they are hidden.
    pub(super) fn has_collapsed_logs(&self) -> bool {
        !self.logs_shown && self.view.resource.has_logs()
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

    /// Shrinks the panes as needed to leave room for the table.
    pub(super) fn fit(&self, layout: Layout, available: Size<f32>) -> Layout {
        let limit = |size: f32, least: f32, available: f32| {
            size.clamp(least, (available - least).max(least))
        };
        let room_beside =
            |shown: bool, width: f32| available.width - if shown { width } else { 0.0 };
        let left_width = limit(
            layout.left_width,
            MIN_PANE_WIDTH,
            room_beside(self.detail_shown, MIN_PANE_WIDTH),
        );
        Layout {
            left_width,
            right_width: limit(
                layout.right_width,
                MIN_PANE_WIDTH,
                room_beside(self.explorer_shown, left_width),
            ),
            logs_height: limit(layout.logs_height, MIN_PANE_HEIGHT, available.height),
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
            Divider::Explorer => layout.left_width = distance(x - event.bounds.left()),
            Divider::Logs => layout.logs_height = distance(event.bounds.bottom() - y),
            Divider::Detail => layout.right_width = distance(event.bounds.right() - x),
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
        let vertical = !matches!(divider, Divider::Logs);
        // A thin line is hard to hit, so the handle reaches over the panes beside it.
        let handle = div()
            .id(id)
            .group(DIVIDER_GROUP)
            .absolute()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .map(|handle| {
                if vertical {
                    handle
                        .top_0()
                        .left(px(-4.))
                        .w(px(9.))
                        .h_full()
                        .cursor_col_resize()
                } else {
                    handle
                        .left_0()
                        .top(px(-4.))
                        .h(px(9.))
                        .w_full()
                        .cursor_row_resize()
                }
            })
            .child(
                div()
                    .map(|line| {
                        if vertical {
                            line.w(px(2.)).h_full()
                        } else {
                            line.h(px(2.)).w_full()
                        }
                    })
                    .group_hover(DIVIDER_GROUP, |line| line.bg(rgb(theme::ACCENT))),
            )
            .tooltip(tooltip("Drag to resize, double-click to reset", ""))
            .on_drag(drag, |_, _, _, cx| cx.new(|_| Empty))
            .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    reset_size(divider, cx);
                    cx.notify();
                }
            }));
        div()
            .relative()
            .flex_none()
            .map(|line| {
                if vertical {
                    line.w(px(1.)).h_full()
                } else {
                    line.h(px(1.)).w_full()
                }
            })
            .bg(rgb(theme::BORDER))
            .child(deferred(handle))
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
            .border_1()
            .border_color(self.pane_color(Pane::Logs))
            .on_click(cx.listener(|this, _, _, cx| this.focus_pane(Pane::Logs, cx)))
            .child(self.logs.clone())
    }

    /// The bar that stands in for the logs while they are hidden.
    pub(super) fn render_collapsed_logs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("collapsed-logs")
            .group(COLLAPSED_LOGS_GROUP)
            .flex_none()
            .h(theme::scaled(28.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .bg(rgb(theme::PANEL))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .text_color(rgb(theme::MUTED))
            .cursor_pointer()
            .hover(|bar| bar.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT)))
            .tooltip(tooltip("Show logs", "l"))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_logs(cx)))
            .child(icon(Icon::Logs, theme::MUTED))
            .child("Logs")
            .child(div().flex_1())
            .child(
                icon(Icon::ChevronUp, theme::MUTED).group_hover(COLLAPSED_LOGS_GROUP, |glyph| {
                    glyph.text_color(rgb(theme::TEXT))
                }),
            )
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
            .border_1()
            .border_color(self.pane_color(Pane::Detail))
            .on_click(cx.listener(|this, _, _, cx| this.focus_pane(Pane::Detail, cx)))
            .child(self.detail.clone())
    }

    /// The color of a pane's border, which marks the focused one.
    pub(super) fn pane_color(&self, pane: Pane) -> Hsla {
        if pane == self.pane {
            rgb(theme::ACCENT).into()
        } else {
            transparent_black()
        }
    }
}
