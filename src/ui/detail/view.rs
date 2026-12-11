use gpui::{Context, SharedString, Window, div, prelude::*, rgb};

use super::{Detail, Mode};
use crate::{
    assets::Icon,
    ui::{
        components::tab,
        text_view::{copy_button, fold_button},
        theme,
    },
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
            .h(theme::scaled(theme::BAR_HEIGHT))
            .pl(theme::scaled(theme::TAB_GUTTER))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .children(self.modes().iter().map(|&mode| {
                tab(
                    mode.label(),
                    mode.icon(),
                    mode.label().into(),
                    mode == self.mode,
                )
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .truncate()
                    .text_color(rgb(theme::MUTED))
                    .child(title),
            )
            .children(fold_button(&self.text, cx))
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
