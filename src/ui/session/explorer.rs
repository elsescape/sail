//! The left pane: common resources and their shortcuts.

use gpui::{Context, FontWeight, div, prelude::*, rgb};

use super::{Pane, Session};
use crate::{
    k8s::CATALOG,
    ui::{
        commands::display_keys,
        components::icon,
        resource_style::{resource_icon, section_color},
        theme,
    },
};

impl Session {
    pub(super) fn render_explorer(
        &self,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let current = self.view.resource.qualified_name();
        let mut list = div()
            .id("explorer")
            .flex_none()
            .w(theme::scaled(width))
            .h_full()
            .pb_2()
            .overflow_y_scroll()
            .bg(rgb(theme::PANEL))
            .border_t_2()
            .border_color(self.pane_color(Pane::Explorer));
        let mut section = "";
        for (ix, entry) in CATALOG.iter().enumerate() {
            if entry.section != section {
                section = entry.section;
                list = list.child(
                    div()
                        .px_3()
                        .pt_3()
                        .pb_1()
                        .text_size(theme::scaled(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(section_color(section)))
                        .child(section.to_uppercase()),
                );
            }
            let resource = entry.resource();
            let (glyph, color) = resource_icon(&resource);
            let is_current = resource.qualified_name() == current;
            let has_cursor = self.pane == Pane::Explorer && self.explorer_cursor == ix;
            list = list.child(
                div()
                    .id(ix)
                    .mx_1()
                    .px_2()
                    .h(theme::scaled(26.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(!is_current && !has_cursor, |row| {
                        row.hover(|row| row.bg(rgb(theme::HOVER)))
                    })
                    .when(is_current, |row| {
                        row.bg(rgb(theme::SELECTED_INACTIVE))
                            .text_color(rgb(theme::ACCENT))
                    })
                    .when(has_cursor, |row| row.bg(rgb(theme::SELECTED)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_resource(CATALOG[ix].resource(), None, cx);
                    }))
                    .child(icon(glyph, color))
                    .child(div().flex_1().min_w_0().truncate().child(entry.label))
                    .child(
                        div()
                            .flex_none()
                            .font_family(theme::MONO)
                            .text_size(theme::scaled(11.))
                            .text_color(rgb(theme::MUTED))
                            .child(display_keys(entry.keys)),
                    ),
            );
        }
        list
    }
}
