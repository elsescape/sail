//! The panes: which is focused, and how large they are.

use gpui::{
    App, Context, Div, Hsla, KeyContext, Pixels, Size, Stateful, Window, div, prelude::*, rgb,
    size, transparent_black,
};

use super::{
    Session,
    bottom::{BottomSize, BottomTab},
    dividers::Divider,
};
use crate::{
    settings::{self, Layout},
    ui::{
        commands::{LOGS_CONTEXT, SESSION_CONTEXT, TEXT_CONTEXT},
        components::{icon_button, tooltip},
        detail::Mode,
        theme,
    },
};

const MIN_PANE_WIDTH: f32 = 150.0;
/// The width of a collapsed side pane.
const STRIP_WIDTH: f32 = 39.0;
const MIN_PANE_HEIGHT: f32 = 100.0;
/// The height of the tabs, header and status bar around the panes.
const CHROME_HEIGHT: f32 = 96.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pane {
    Table,
    Bottom,
    Detail,
}

/// How much room the window has for panes, before zooming.
pub(super) fn panes_size(window: &Window, zoom: f32) -> Size<f32> {
    let window = unzoomed(window.viewport_size(), zoom);
    size(window.width, window.height - CHROME_HEIGHT)
}

pub(super) fn unzoomed(size: Size<Pixels>, zoom: f32) -> Size<f32> {
    size.map(|length| f32::from(length) / zoom)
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
        .bg(rgb(theme::colors().panel))
        .border_color(rgb(theme::colors().border))
}

/// Shrinks the panes as needed to leave room for the table.
pub(super) fn fit(layout: Layout, available: Size<f32>) -> Layout {
    let limit =
        |size: f32, least: f32, available: f32| size.clamp(least, (available - least).max(least));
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

impl Session {
    pub(super) fn focus_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        let leaves_terminal =
            self.pane == Pane::Bottom && pane != Pane::Bottom && self.shows_local_terminal();
        let maximized = self.maximized();
        // A pane that is collapsed is shown only while it has the focus.
        self.set_peeking_detail(
            pane == Pane::Detail && settings::layout(cx).right_collapsed,
            cx,
        );
        if pane != Pane::Bottom
            && self.peeking_bottom
            // Not to hide what would be lost.
            && !self.manifest.read(cx).has_changes(cx)
        {
            self.resize_bottom(BottomSize::Collapsed, cx);
        }
        // While a pane fills the window, the focused one does, so that leaving it goes back.
        if maximized.is_some_and(|maximized| maximized != pane) {
            self.set_maximized(pane, cx);
        }
        self.pane = pane;
        if leaves_terminal {
            self.retry_after_login(cx);
        }
        cx.notify();
    }

    fn set_peeking_detail(&mut self, peeking: bool, cx: &mut Context<Self>) {
        if self.peeking_detail != peeking {
            self.peeking_detail = peeking;
            self.detail
                .update(cx, |detail, cx| detail.set_peeking(peeking, cx));
        }
    }

    /// Whether only a strip is left of the details.
    pub(super) fn is_detail_collapsed(&self, cx: &App) -> bool {
        settings::layout(cx).right_collapsed && !self.peeking_detail
    }

    /// Collapses the details, or shows them until they are collapsed again.
    pub(super) fn toggle_detail(&mut self, cx: &mut Context<Self>) {
        let collapse = !self.is_detail_collapsed(cx);
        settings::update_layout(cx, |layout| layout.right_collapsed = collapse);
        self.set_peeking_detail(false, cx);
        self.focus_pane(Pane::Table, cx);
    }

    /// Which shortcuts work in the focused pane.
    pub(super) fn key_context(&self) -> KeyContext {
        let mut context = KeyContext::default();
        context.add(SESSION_CONTEXT);
        if self.pane != Pane::Table {
            context.add(TEXT_CONTEXT);
        }
        if self.pane == Pane::Bottom && self.visible_tab() == Some(BottomTab::Logs) {
            context.add(LOGS_CONTEXT);
        }
        context
    }

    /// Moves the cursor of the focused pane.
    pub(super) fn move_by(&mut self, rows: isize, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Table => self.select(self.selected.saturating_add_signed(rows), cx),
            Pane::Bottom => {
                if let Some(text) = self.bottom_text(cx) {
                    text.read(cx).scroll_by(rows, cx);
                }
            }
            Pane::Detail => self
                .detail
                .update(cx, |detail, cx| detail.scroll_by(rows, cx)),
        }
        cx.notify();
    }

    pub(super) fn move_to(&mut self, row: usize, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Table => self.select(row, cx),
            Pane::Bottom => {
                if let Some(text) = self.bottom_text(cx) {
                    text.read(cx).scroll_to(row);
                }
            }
            Pane::Detail => self
                .detail
                .update(cx, |detail, cx| detail.scroll_to(row, cx)),
        }
        cx.notify();
    }

    /// Lets the focused pane fill the window, or gives the others room again.
    pub(super) fn toggle_zoomed_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.pane {
            Pane::Bottom => self.toggle_zoomed_bottom(window, cx),
            pane => self.toggle_zoomed(pane, cx),
        }
    }

    /// Lets the table or the details fill the window, or gives the others room again.
    pub(super) fn toggle_zoomed(&mut self, pane: Pane, cx: &mut Context<Self>) {
        self.set_zoomed((self.zoomed != Some(pane)).then_some(pane), cx);
    }

    /// The pane that fills the window, if one does.
    fn maximized(&self) -> Option<Pane> {
        match self.zoomed {
            Some(zoomed) => Some(zoomed),
            None if self.has_zoomed_bottom() => Some(Pane::Bottom),
            None => None,
        }
    }

    /// Lets `pane` fill the window in place of another.
    fn set_maximized(&mut self, pane: Pane, cx: &mut Context<Self>) {
        if pane == Pane::Bottom {
            self.set_zoomed(None, cx);
            self.resize_bottom(BottomSize::Zoomed, cx);
        } else {
            self.unzoom_bottom(cx);
            self.set_zoomed(Some(pane), cx);
        }
    }

    pub(super) fn set_zoomed(&mut self, zoomed: Option<Pane>, cx: &mut Context<Self>) {
        self.zoomed = zoomed;
        let detail = zoomed == Some(Pane::Detail);
        self.detail
            .update(cx, |view, cx| view.set_zoomed(detail, cx));
        cx.notify();
    }

    /// Whether this pane is hidden by another that fills the window.
    pub(super) fn is_covered(&self, pane: Pane) -> bool {
        self.maximized().is_some_and(|maximized| maximized != pane)
    }

    pub(super) fn show_detail(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.focus_pane(Pane::Detail, cx);
        self.detail
            .update(cx, |detail, cx| detail.set_mode(mode, cx));
        cx.notify();
    }

    /// What is left of the details when collapsed: an icon for each thing they can show.
    pub(super) fn render_detail_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        strip("detail-strip")
            .border_l_1()
            .children(Mode::ALL.map(|mode| {
                icon_button(mode.label(), mode.icon(), theme::colors().muted)
                    .size(theme::scaled(26.))
                    .tooltip(tooltip(mode.label(), mode.keys()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // Unlike a shortcut, a click on the strip means to keep them open.
                        settings::update_layout(cx, |layout| layout.right_collapsed = false);
                        this.show_detail(mode, cx);
                    }))
            }))
    }

    pub(super) fn render_detail(
        &self,
        width: Option<f32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("detail")
            .map(|detail| match width {
                Some(width) => detail.flex_none().w(theme::scaled(width)),
                None => detail.flex_1().min_w_0(),
            })
            .h_full()
            .bg(rgb(theme::colors().panel))
            .border_1()
            .border_color(self.pane_color(Pane::Detail))
            .on_click(cx.listener(|this, _, _, cx| this.focus_pane(Pane::Detail, cx)))
            .child(self.detail.clone())
    }

    /// The color of a pane's border, which marks the focused one.
    pub(super) fn pane_color(&self, pane: Pane) -> Hsla {
        if pane == self.pane {
            rgb(theme::colors().accent).into()
        } else {
            transparent_black()
        }
    }

    pub(super) fn render_panes(
        &self,
        filtering: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let panes = div()
            .flex_1()
            .min_h_0()
            .flex()
            .on_drag_move(cx.listener(Self::drag_divider));
        if self.has_zoomed_bottom() {
            return panes.child(self.render_bottom(None, cx));
        }
        match self.zoomed {
            Some(Pane::Table) => {
                let middle = div().flex_1().min_w_0().h_full().flex().flex_col();
                return panes.child(middle.child(self.render_table(filtering, cx)));
            }
            Some(Pane::Detail) => return panes.child(self.render_detail(None, cx)),
            _ => {}
        }
        let layout = settings::layout(cx);
        let available = panes_size(window, layout.zoom);
        let layout = Layout {
            right_collapsed: self.is_detail_collapsed(cx),
            ..fit(layout, available)
        };
        let middle = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(self.render_table(filtering, cx))
            .when(self.visible_tab().is_none(), |middle| {
                middle.child(self.render_bottom_bar(cx))
            })
            .when(self.visible_tab().is_some(), |middle| {
                middle
                    .child(self.render_divider(Divider::Bottom, cx))
                    .child(self.render_bottom(Some(layout.logs_height), cx))
            });
        panes
            .map(|panes| {
                if layout.left_collapsed {
                    panes.child(self.render_explorer_strip(cx))
                } else {
                    panes
                        .child(self.render_explorer(layout.left_width, cx))
                        .child(self.render_divider(Divider::Explorer, cx))
                }
            })
            .child(middle)
            .map(|panes| {
                if layout.right_collapsed {
                    panes.child(self.render_detail_strip(cx))
                } else {
                    panes
                        .child(self.render_divider(Divider::Detail, cx))
                        .child(self.render_detail(Some(layout.right_width), cx))
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;

    fn open(cx: &mut TestAppContext) -> (Entity<Session>, &mut VisualTestContext) {
        cx.add_window_view(|_, cx| Session::new("sail-test-a".into(), cx))
    }

    #[gpui::test]
    fn shows_collapsed_details_while_they_have_the_focus(cx: &mut TestAppContext) {
        let (session, cx) = open(cx);
        session.update(cx, |session, cx| {
            assert!(session.is_detail_collapsed(cx));
            session.focus_pane(Pane::Detail, cx);
            assert!(!session.is_detail_collapsed(cx));
            session.focus_pane(Pane::Table, cx);
            assert!(session.is_detail_collapsed(cx));

            // Once they are expanded on purpose, they stay.
            session.toggle_detail(cx);
            session.focus_pane(Pane::Detail, cx);
            session.focus_pane(Pane::Table, cx);
            assert!(!session.is_detail_collapsed(cx));
            session.toggle_detail(cx);
            assert!(session.is_detail_collapsed(cx));
        });
    }

    #[gpui::test]
    fn shows_the_bottom_pane_while_it_has_the_focus(cx: &mut TestAppContext) {
        let (session, cx) = open(cx);
        session.update_in(cx, |session, window, cx| {
            session.show_tab(BottomTab::Manifest, cx);
            session.focus_pane(Pane::Bottom, cx);
            assert!(session.visible_tab().is_some());
            session.focus_pane(Pane::Table, cx);
            assert!(session.visible_tab().is_none());

            session.toggle_bottom(window, cx);
            session.focus_pane(Pane::Table, cx);
            assert!(session.visible_tab().is_some());
            session.toggle_bottom(window, cx);
            assert!(session.visible_tab().is_none());
        });
    }

    #[gpui::test]
    fn the_focused_pane_fills_the_window_while_one_does(cx: &mut TestAppContext) {
        let (session, cx) = open(cx);
        session.update(cx, |session, cx| {
            session.toggle_zoomed(Pane::Table, cx);
            session.focus_pane(Pane::Detail, cx);
            assert_eq!(session.maximized(), Some(Pane::Detail));
            session.focus_pane(Pane::Table, cx);
            assert_eq!(session.maximized(), Some(Pane::Table));
            assert!(session.is_detail_collapsed(cx));

            session.show_tab(BottomTab::Manifest, cx);
            session.focus_pane(Pane::Bottom, cx);
            assert_eq!(session.maximized(), Some(Pane::Bottom));
            session.focus_pane(Pane::Table, cx);
            assert_eq!(session.maximized(), Some(Pane::Table));
            assert!(session.visible_tab().is_none());

            // Nor does closing what the bottom pane showed in its place give the window back.
            session.show_tab(BottomTab::Manifest, cx);
            session.focus_pane(Pane::Bottom, cx);
            session.restore_bottom((BottomTab::Logs, BottomSize::Collapsed), cx);
            session.focus_pane(Pane::Table, cx);
            assert_eq!(session.maximized(), Some(Pane::Table));

            // Without a pane that fills the window, none comes to.
            session.toggle_zoomed(Pane::Table, cx);
            session.focus_pane(Pane::Detail, cx);
            assert_eq!(session.maximized(), None);
        });
    }

    #[test]
    fn fits_panes_into_the_window() {
        let layout = Layout {
            right_collapsed: false,
            ..Layout::default()
        };
        assert_eq!(fit(layout, size(1440.0, 800.0)), layout);

        let small = fit(layout, size(500.0, 150.0));
        assert_eq!(small.left_width + small.right_width, 350.0);
        assert_eq!(small.logs_height, MIN_PANE_HEIGHT);
        // Even when there is no room at all.
        assert_eq!(fit(layout, size(0.0, 0.0)).left_width, MIN_PANE_WIDTH);

        let collapsed = Layout {
            left_collapsed: true,
            ..layout
        };
        assert_eq!(fit(collapsed, size(500.0, 800.0)).right_width, 311.0);
    }
}
