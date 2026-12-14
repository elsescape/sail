//! What the user can change about Sail, in one place.

use gpui::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, MouseButton, Window, div,
    prelude::*, rgb, rgba,
};

use super::{Workspace, ZOOM_STEP, popups::Popup, shortcuts::key_cap, zoom_by};
use crate::{
    assets::Icon,
    settings,
    ui::{
        commands::*,
        components::{icon, tooltip},
        theme,
    },
    update,
};

const SWITCH_WIDTH: f32 = 30.0;
const SWITCH_HEIGHT: f32 = 18.0;
const KNOB_SIZE: f32 = 14.0;

pub(super) struct Dismissed;

pub(super) struct Preferences {
    focus_handle: FocusHandle,
}

impl EventEmitter<Dismissed> for Preferences {}

impl Preferences {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self { focus_handle }
    }

    fn render_general(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let checks = settings::checks_for_updates(cx);
        section("General").child(row(
            "Check for updates",
            "Look for a newer release of Sail on GitHub once a day",
            switch("check-for-updates", checks)
                .on_click(cx.listener(move |_, _, _, cx| {
                    settings::set_checks_for_updates(!checks, cx);
                    update::follow_settings(cx);
                    cx.notify();
                }))
                .into_any_element(),
        ))
    }

    fn render_appearance(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let zoom = settings::layout(cx).zoom;
        let stepper = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                button("zoom-out", "−")
                    .tooltip(tooltip("Zoom out", shortcut(&ZoomOut)))
                    .on_click(cx.listener(|_, _, _, cx| zoom_by(-ZOOM_STEP, cx))),
            )
            .child(
                div()
                    .w(theme::scaled(48.))
                    .flex()
                    .justify_center()
                    .font_family(theme::MONO)
                    .child(format!("{:.0}%", zoom * 100.)),
            )
            .child(
                button("zoom-in", "+")
                    .tooltip(tooltip("Zoom in", shortcut(&ZoomIn)))
                    .on_click(cx.listener(|_, _, _, cx| zoom_by(ZOOM_STEP, cx))),
            )
            .child(
                button("reset-zoom", "Reset")
                    .tooltip(tooltip("Reset zoom", shortcut(&ResetZoom)))
                    .on_click(cx.listener(|_, _, _, cx| {
                        settings::set_zoom(1.0, cx);
                        cx.refresh_windows();
                    })),
            );
        section("Appearance").child(row(
            "Zoom",
            "How large to draw everything, in every window",
            stepper.into_any_element(),
        ))
    }

    fn render_layout(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        section("Layout").child(row(
            "Pane sizes",
            "Give the explorer, details and bottom pane their first sizes again",
            button("reset-panes", "Reset")
                .on_click(cx.listener(|_, _, _, cx| {
                    settings::reset_pane_sizes(cx);
                    cx.refresh_windows();
                }))
                .into_any_element(),
        ))
    }
}

fn section(title: &'static str) -> gpui::Div {
    div().flex().flex_col().child(
        div()
            .h(theme::scaled(32.))
            .px(theme::scaled(theme::GUTTER))
            .flex()
            .items_end()
            .pb_1()
            .text_size(theme::scaled(11.))
            .text_color(rgb(theme::ACCENT))
            .child(title),
    )
}

/// A setting: what it is, what it does, and what changes it.
fn row(label: &'static str, description: &'static str, control: AnyElement) -> impl IntoElement {
    div()
        .min_h(theme::scaled(52.))
        .px(theme::scaled(theme::GUTTER))
        .py_2()
        .flex()
        .items_center()
        .gap_4()
        .border_t_1()
        .border_color(rgb(theme::BORDER))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(label)
                .child(
                    div()
                        .text_size(theme::scaled(11.))
                        .text_color(rgb(theme::MUTED))
                        .child(description),
                ),
        )
        .child(div().flex_none().child(control))
}

fn switch(id: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
    let inset = (SWITCH_HEIGHT - KNOB_SIZE) / 2.0;
    div()
        .id(id)
        .w(theme::scaled(SWITCH_WIDTH))
        .h(theme::scaled(SWITCH_HEIGHT))
        .px(theme::scaled(inset))
        .flex()
        .items_center()
        .when(on, |track| track.justify_end())
        .rounded_full()
        .cursor_pointer()
        .bg(rgb(if on { theme::ACCENT } else { theme::BORDER }))
        .child(
            div()
                .size(theme::scaled(KNOB_SIZE))
                .rounded_full()
                .bg(rgb(if on { theme::BACKGROUND } else { theme::MUTED })),
        )
}

fn button(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(theme::scaled(26.))
        .px_3()
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(rgb(theme::BORDER))
        .cursor_pointer()
        .hover(|button| button.bg(rgb(theme::HOVER)))
        .child(label)
}

impl Focusable for Preferences {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Preferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div()
            .w(theme::scaled(560.))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::ELEVATED))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .rounded_lg()
            .shadow_lg()
            .overflow_hidden()
            .occlude()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(Dismissed)))
            .child(
                div()
                    .flex_none()
                    .h(theme::scaled(42.))
                    .px(theme::scaled(theme::GUTTER))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(theme::scaled(15.))
                    .child(icon(Icon::Settings, theme::ACCENT))
                    .child("Settings"),
            )
            .child(
                div()
                    .id("settings")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb_2()
                    .child(self.render_general(cx))
                    .child(self.render_appearance(cx))
                    .child(self.render_layout(cx)),
            )
            .child(
                div()
                    .flex_none()
                    .p_2()
                    .flex()
                    .justify_end()
                    .border_t_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .id("close")
                            .h(theme::scaled(28.))
                            .pl_3()
                            .pr_1()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .cursor_pointer()
                            .hover(|button| button.bg(rgb(theme::HOVER)))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Dismissed)))
                            .child("Close")
                            .child(
                                div()
                                    .text_size(theme::scaled(11.))
                                    .child(key_cap("esc".into())),
                            ),
                    ),
            );
        div()
            .key_context(PREFERENCES_CONTEXT)
            .track_focus(&self.focus_handle)
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x0000_0066))
            .p(theme::scaled(16.))
            .flex()
            .items_center()
            .justify_center()
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(Dismissed)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(panel)
    }
}

impl Workspace {
    pub(super) fn show_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let view = cx.new(|cx| Preferences::new(window, cx));
        let subscription = cx.subscribe_in(&view, window, |this, _, _: &Dismissed, window, cx| {
            this.popup = None;
            this.focus_content(window, cx);
            cx.notify();
        });
        self.popup = Some(Popup {
            view: view.into(),
            choices: Vec::new(),
            _loading: None,
            _subscription: subscription,
        });
        cx.notify();
    }
}
