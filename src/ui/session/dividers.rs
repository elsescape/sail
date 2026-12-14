//! The lines between panes, which can be dragged to resize them.

use gpui::{
    App, ClickEvent, Context, DragMoveEvent, Empty, EntityId, Pixels, Point, Window, deferred, div,
    prelude::*, px, rgb,
};

use super::{
    Session,
    panes::{fit, unzoomed},
};
use crate::{
    settings::{self, Layout},
    ui::{components::tooltip, theme},
};

const GROUP: &str = "divider";

#[derive(Clone, Copy)]
pub(super) enum Divider {
    Explorer,
    Bottom,
    Detail,
}

/// Carried while a divider is dragged.
pub(super) struct DividerDrag {
    session: EntityId,
    divider: Divider,
}

/// Gives the pane beside `divider` the size it has at first.
fn reset_size(divider: Divider, cx: &mut App) {
    let normal = Layout::default();
    settings::update_layout(cx, |layout| match divider {
        Divider::Explorer => layout.left_width = normal.left_width,
        Divider::Detail => layout.right_width = normal.right_width,
        Divider::Bottom => layout.logs_height = normal.logs_height,
    });
}

impl Session {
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
        let divider = drag.divider;
        let Point { x, y } = event.event.position;
        let bounds = event.bounds;
        let zoom = settings::layout(cx).zoom;
        let available = unzoomed(bounds.size, zoom);
        let distance = |length: Pixels| f32::from(length) / zoom;
        // Only the pane being dragged changes; the others keep the size they have in a larger window.
        settings::update_layout(cx, |layout| match divider {
            Divider::Explorer => {
                layout.left_width = distance(x - bounds.left());
                layout.left_width = fit(*layout, available).left_width;
            }
            Divider::Bottom => {
                layout.logs_height = distance(bounds.bottom() - y);
                layout.logs_height = fit(*layout, available).logs_height;
            }
            Divider::Detail => {
                layout.right_width = distance(bounds.right() - x);
                layout.right_width = fit(*layout, available).right_width;
            }
        });
        cx.notify();
    }

    pub(super) fn render_divider(
        &self,
        divider: Divider,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = match divider {
            Divider::Explorer => "explorer-divider",
            Divider::Bottom => "bottom-divider",
            Divider::Detail => "detail-divider",
        };
        let drag = DividerDrag {
            session: cx.entity_id(),
            divider,
        };
        let vertical = !matches!(divider, Divider::Bottom);
        // A thin line is hard to hit, so the handle reaches over the panes beside it.
        let handle = div()
            .id(id)
            .group(GROUP)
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
                    .group_hover(GROUP, |line| line.bg(rgb(theme::colors().accent))),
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
            .bg(rgb(theme::colors().border))
            .child(deferred(handle))
    }
}
