use gpui::{Context, SharedString, Window, div, prelude::*, rgb};

use super::{Detail, Mode};
use crate::{
    assets::Icon,
    ui::{components::icon, text_view::copy_button, theme},
};

impl Mode {
    pub fn icon(self) -> Icon {
        match self {
            Self::Describe => Icon::Info,
            Self::Yaml => Icon::Code,
            Self::Decoded => Icon::Key,
        }
    }
}

impl Detail {
    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = self
            .target
            .as_ref()
            .map_or_else(SharedString::default, |(_, object)| {
                object.name.clone().into()
            });
        div()
            .flex_none()
            .h(theme::scaled(30.))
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
                    .h(theme::scaled(22.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
                    .when(active, |tab| tab.bg(rgb(theme::ELEVATED)))
                    .when(!active, |tab| tab.hover(|tab| tab.bg(rgb(theme::HOVER))))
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
            .child(copy_button(&self.text, cx))
    }
}

impl Render for Detail {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_header(cx))
            .child(div().flex_1().min_h_0().child(self.text.clone()))
    }
}
