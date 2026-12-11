use std::ops::Range;

use gpui::{
    Context, ListHorizontalSizingBehavior, MouseButton, SharedString, Window, div, prelude::*, px,
    rgb, uniform_list,
};

use super::{Content, Detail, Mode, line::LINE_HEIGHT};
use crate::{
    assets::Icon,
    ui::{components::icon, theme},
};

impl Mode {
    fn icon(self) -> Icon {
        match self {
            Self::Describe => Icon::Info,
            Self::Yaml => Icon::Code,
            Self::Decoded => Icon::Key,
            Self::Logs => Icon::Logs,
        }
    }
}

impl Detail {
    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = self
            .target
            .as_ref()
            .map_or_else(SharedString::default, |t| t.object.name.clone().into());
        div()
            .flex_none()
            .h(px(30.))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .children(self.modes().iter().map(|&mode| {
                let active = mode == self.mode;
                div()
                    .id(mode.label())
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
                    .when(active, |tab| tab.bg(rgb(theme::ELEVATED)))
                    .hover(|tab| tab.bg(rgb(theme::HOVER)))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
                    .child(icon(
                        mode.icon(),
                        if active { theme::ACCENT } else { theme::MUTED },
                    ))
                    .child(mode.label())
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl_2()
                    .truncate()
                    .text_color(rgb(theme::MUTED))
                    .child(title),
            )
            .child(self.render_copy_button(cx))
    }

    fn render_copy_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (glyph, color) = if self.copied.is_some() {
            (Icon::Check, theme::GREEN)
        } else {
            (Icon::Copy, theme::MUTED)
        };
        div()
            .id("copy")
            .flex_none()
            .p_1()
            .rounded_md()
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme::HOVER)))
            .on_click(cx.listener(|this, _, _, cx| this.copy_all(cx)))
            .child(icon(glyph, color))
    }

    fn render_lines(&self, longest: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        uniform_list(
            "detail-lines",
            self.lines.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|ix| this.render_line(ix, cx)).collect()
            }),
        )
        .track_scroll(&self.scroll)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_width_from_item(Some(longest))
        .size_full()
        .font_family(theme::MONO)
        .text_size(px(theme::MONO_SIZE))
        .line_height(px(LINE_HEIGHT))
    }
}

impl Render for Detail {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = |text: SharedString, color: u32| {
            div()
                .id("detail-message")
                .size_full()
                .overflow_y_scroll()
                .p_3()
                .text_color(rgb(color))
                .child(text)
                .into_any_element()
        };
        let body = match &self.content {
            _ if self.target.is_none() => message("Nothing selected".into(), theme::MUTED),
            Content::Loading => message("Loading…".into(), theme::MUTED),
            Content::Error(error) => message(error.clone(), theme::RED),
            Content::Text { .. } if self.lines.is_empty() => {
                message("No output".into(), theme::MUTED)
            }
            Content::Text { longest, .. } => self.render_lines(*longest, cx).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .child(self.render_header(cx))
            .child(div().flex_1().min_h_0().child(body))
    }
}
