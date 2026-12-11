//! The panes: which is focused, and how large they are.

use gpui::{
    App, ClickEvent, Context, Div, DragMoveEvent, Empty, EntityId, Hsla, Pixels, Point, Size,
    Stateful, Window, deferred, div, prelude::*, px, rgb, size, transparent_black,
};

use super::Session;
use crate::{
    assets::Icon,
    settings::{self, Layout},
    ui::{
        components::{icon, icon_button, tooltip},
        detail::Mode,
        theme,
    },
};

const MIN_PANE_WIDTH: f32 = 150.0;
/// The width of a collapsed side pane.
const STRIP_WIDTH: f32 = 40.0;
const MIN_PANE_HEIGHT: f32 = 100.0;
/// The height of the tabs, header and hints around the panes.
const CHROME_HEIGHT: f32 = 96.0;
const COLLAPSED_LOGS_GROUP: &str = "collapsed-logs";
const DIVIDER_GROUP: &str = "divider";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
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

/// Shows the right pane in full if it is collapsed.
fn expand_detail(cx: &mut App) {
    let layout = settings::layout(cx);
    if layout.right_collapsed {
        settings::set_layout(
            Layout {
                right_collapsed: false,
                ..layout
            },
            cx,
        );
    }
}

/// The frame of a collapsed side pane.
pub(super) fn strip(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w(theme::scaled(STRIP_WIDTH))
        .h_full()
        .py_2()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .overflow_y_scroll()
        .bg(rgb(theme::PANEL))
        .border_color(rgb(theme::BORDER))
}

impl Session {
    pub(super) fn focus_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        if pane == Pane::Detail {
            expand_detail(cx);
        }
        if pane != Pane::Logs {
            self.zoom_logs(false, cx);
        }
        self.pane = pane;
        cx.notify();
    }

    /// Moves the cursor of the focused pane.
    pub(super) fn move_by(&mut self, rows: isize, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Table => self.select(self.selected.saturating_add_signed(rows), cx),
            Pane::Logs => self.logs.read(cx).text().read(cx).scroll_by(rows, cx),
            Pane::Detail => self.detail.read(cx).text().read(cx).scroll_by(rows, cx),
        }
        cx.notify();
    }

    pub(super) fn move_to(&mut self, row: usize, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Table => self.select(row, cx),
            Pane::Logs => self.logs.read(cx).text().read(cx).scroll_to(row),
            Pane::Detail => self.detail.read(cx).text().read(cx).scroll_to(row),
        }
        cx.notify();
    }

    pub(super) fn show_detail(&mut self, mode: Mode, cx: &mut Context<Self>) {
        expand_detail(cx);
        self.zoom_logs(false, cx);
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
        if !self.logs_shown {
            self.focus_pane(Pane::Table, cx);
        }
        self.update_detail(cx);
        cx.notify();
    }

    /// Whether the logs cover the other panes.
    pub(super) fn has_zoomed_logs(&self) -> bool {
        self.logs_zoomed && self.has_logs_pane()
    }

    pub(super) fn toggle_zoomed_logs(&mut self, cx: &mut Context<Self>) {
        if self.has_zoomed_logs() {
            self.focus_pane(Pane::Table, cx);
            return;
        }
        if self.has_collapsed_logs() {
            self.toggle_logs(cx);
        }
        if self.has_logs_pane() {
            self.zoom_logs(true, cx);
            self.focus_pane(Pane::Logs, cx);
        }
    }

    fn zoom_logs(&mut self, zoomed: bool, cx: &mut Context<Self>) {
        if self.logs_zoomed != zoomed {
            self.logs_zoomed = zoomed;
            self.logs.update(cx, |logs, cx| logs.set_zoomed(zoomed, cx));
        }
    }

    /// Shrinks the panes as needed to leave room for the table.
    pub(super) fn fit(layout: Layout, available: Size<f32>) -> Layout {
        let limit = |size: f32, least: f32, available: f32| {
            size.clamp(least, (available - least).max(least))
        };
        let width = |collapsed: bool, width: f32| if collapsed { STRIP_WIDTH } else { width };
        let least_right = width(layout.right_collapsed, MIN_PANE_WIDTH);
        let left_width = limit(
            layout.left_width,
            MIN_PANE_WIDTH,
            available.width - least_right,
        );
        let left = width(layout.left_collapsed, left_width);
        Layout {
            left_width,
            right_width: limit(layout.right_width, MIN_PANE_WIDTH, available.width - left),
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
        let layout = Self::fit(layout, unzoomed(event.bounds.size, zoom));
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
        height: Option<f32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("logs")
            .map(|pane| match height {
                Some(height) => pane.flex_none().h(theme::scaled(height)),
                None => pane.flex_1().min_h_0(),
            })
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

    /// What is left of the details when collapsed: an icon for each thing they can show.
    pub(super) fn render_detail_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let modes = self.detail.read(cx).modes();
        strip("detail-strip")
            .border_l_1()
            .children(modes.iter().map(|&mode| {
                icon_button(mode.label(), mode.icon(), theme::MUTED)
                    .size(theme::scaled(26.))
                    .tooltip(tooltip(mode.label(), ""))
                    .on_click(cx.listener(move |this, _, _, cx| this.show_detail(mode, cx)))
            }))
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
