use std::ops::Range;

use gpui::{
    Context, Entity, ListHorizontalSizingBehavior, MouseButton, SharedString, Window, div,
    prelude::*, rgb, uniform_list,
};

use super::{Content, TextView, line::LINE_HEIGHT};
use crate::{
    assets::Icon,
    ui::{
        components::{icon_button, tooltip},
        theme,
    },
};

/// A button that copies everything in `view`.
pub fn copy_button<T: 'static>(
    view: &Entity<TextView>,
    cx: &mut Context<T>,
) -> impl IntoElement + use<T> {
    let (glyph, color) = if view.read(cx).copied.is_some() {
        (Icon::Check, theme::GREEN)
    } else {
        (Icon::Copy, theme::MUTED)
    };
    let view = view.clone();
    icon_button("copy", glyph, color)
        .tooltip(tooltip("Copy all", ""))
        .on_click(move |_, _, cx| view.update(cx, TextView::copy_all))
}

impl TextView {
    fn render_lines(&self, longest: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        uniform_list(
            "lines",
            self.lines.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|ix| this.render_line(ix, cx)).collect()
            }),
        )
        .track_scroll(&self.scroll)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_width_from_item(Some(longest))
        .size_full()
        .py_1()
        .font_family(theme::MONO)
        .text_size(theme::scaled(theme::MONO_SIZE))
        .line_height(theme::scaled(LINE_HEIGHT))
    }
}

impl Render for TextView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = |text: SharedString, color: u32| {
            div()
                .id("message")
                .size_full()
                .overflow_y_scroll()
                .px(theme::scaled(theme::GUTTER))
                .py_2()
                .when(color == theme::MUTED, |message| {
                    message.flex().items_center().justify_center()
                })
                .text_color(rgb(color))
                .child(text)
                .into_any_element()
        };
        let body = match &self.content {
            Content::Empty => message("Nothing selected".into(), theme::MUTED),
            Content::Loading => message("Loading…".into(), theme::MUTED),
            Content::Error(error) => message(error.clone(), theme::RED),
            Content::Text { .. } if self.lines.is_empty() => {
                message("No output".into(), theme::MUTED)
            }
            Content::Text { longest, .. } => self.render_lines(*longest, cx).into_any_element(),
        };
        let stop_selecting = |this: &mut Self| this.selecting = false;
        div()
            .size_full()
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| stop_selecting(this)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| stop_selecting(this)),
            )
            .child(body)
    }
}
