use gpui::{Context, Window, div, prelude::*, rgb};

use super::{Detail, Mode, ToggleZoom};
use crate::ui::{
    components::{key_hint, tab, tooltip, zoom_button},
    text_view::{copy_button, fold_button},
    theme,
};

impl Detail {
    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let warnings = self.warnings();
        let bar = div()
            .flex_none()
            .h(theme::scaled(theme::BAR_HEIGHT))
            .pl(theme::scaled(theme::TAB_GUTTER))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .border_b_1()
            .border_color(rgb(theme::colors().border))
            .children(Mode::ALL.map(|mode| {
                let has_badge = mode == Mode::Events && warnings > 0;
                tab(
                    mode.label(),
                    mode.icon(),
                    mode.label().into(),
                    mode == self.mode,
                )
                .flex_none()
                .tooltip(tooltip(mode.label(), mode.keys()))
                .child(key_hint(mode.keys()))
                .when(has_badge, |tab| {
                    tab.child(
                        div()
                            .text_color(rgb(theme::colors().yellow))
                            .child(warnings.to_string()),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
            }))
            .child(div().flex_1());
        let bar = match self.mode {
            Mode::Describe => bar
                .children(fold_button(&self.text, cx))
                .child(copy_button(&self.text, cx)),
            Mode::Events => bar.child(self.render_copy_events(cx)),
        };
        bar.child(
            zoom_button(self.zoomed).on_click(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(ToggleZoom);
            })),
        )
    }
}

impl Render for Detail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.mode {
            Mode::Describe => self.text.clone().into_any_element(),
            Mode::Events => self.render_events(window, cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_header(cx))
            .child(div().flex_1().min_h_0().child(content))
            .children(self.render_usage())
    }
}
