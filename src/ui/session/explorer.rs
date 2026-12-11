//! The left pane: common resources and their shortcuts.

use gpui::{Context, FontWeight, div, prelude::*, rgb};

use super::{Session, panes::strip};
use crate::{
    k8s::CATALOG,
    ui::{
        commands::display_keys,
        components::{icon, icon_button, tooltip},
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
        let current = self.explorer_resource();
        let mut list = div()
            .id("explorer")
            .flex_none()
            .w(theme::scaled(width))
            .h_full()
            .pb_2()
            .overflow_y_scroll()
            .bg(rgb(theme::PANEL));
        let mut section = "";
        for (ix, entry) in CATALOG.iter().enumerate() {
            if entry.section != section {
                section = entry.section;
                list = list.child(
                    div()
                        .px(theme::scaled(theme::GUTTER))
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
            list = list.child(
                div()
                    .id(ix)
                    .mx(theme::scaled(theme::TAB_GUTTER))
                    .px(theme::scaled(theme::TAB_PADDING))
                    .h(theme::scaled(26.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(!is_current, |row| {
                        row.hover(|row| row.bg(rgb(theme::HOVER)))
                    })
                    .when(is_current, |row| {
                        row.bg(rgb(theme::SELECTED_INACTIVE))
                            .text_color(rgb(theme::ACCENT))
                    })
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

    /// The resource to mark as the current one.
    fn explorer_resource(&self) -> String {
        if self.view.resource.is_containers() {
            CATALOG[0].resource().qualified_name()
        } else {
            self.view.resource.qualified_name()
        }
    }

    /// What is left of the explorer when collapsed: an icon for each resource.
    pub(super) fn render_explorer_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let current = self.explorer_resource();
        let mut section = CATALOG[0].section;
        strip("explorer-strip")
            .border_r_1()
            .children(CATALOG.iter().enumerate().map(|(ix, entry)| {
                let resource = entry.resource();
                let (glyph, color) = resource_icon(&resource);
                let starts_section = section != entry.section;
                section = entry.section;
                icon_button(ix, glyph, color)
                    .size(theme::scaled(26.))
                    .when(starts_section, |button| button.mt_2())
                    .when(resource.qualified_name() == current, |button| {
                        button.bg(rgb(theme::SELECTED_INACTIVE))
                    })
                    .tooltip(tooltip(entry.label, display_keys(entry.keys)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_resource(CATALOG[ix].resource(), None, cx);
                    }))
            }))
    }
}
