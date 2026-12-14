//! The left pane: common resources and their shortcuts.

use gpui::{Context, FontWeight, div, prelude::*, px, rgb};

use super::{Session, panes::strip};
use crate::{
    k8s::{CATALOG, CatalogEntry},
    ui::{
        components::{icon, nav_row, tooltip},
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
            .bg(rgb(theme::colors().panel));
        let mut section = "";
        for (ix, entry) in self.catalog() {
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
                nav_row(ix, is_current)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_resource(CATALOG[ix].resource(), None, cx);
                    }))
                    .child(icon(glyph, color))
                    .child(div().flex_1().min_w_0().truncate().child(entry.label))
                    .child(
                        div()
                            .flex_none()
                            .font_family(theme::mono())
                            .text_size(theme::scaled(11.))
                            .text_color(rgb(theme::colors().muted))
                            .child(format!(":{}", entry.alias)),
                    ),
            );
        }
        list
    }

    /// The common resources that this cluster has, such as Argo CD's only where it is installed,
    /// with their positions in the catalog.
    fn catalog(&self) -> impl Iterator<Item = (usize, &'static CatalogEntry)> + use<'_> {
        CATALOG.iter().enumerate().filter(|(_, entry)| {
            let name = entry.resource().qualified_name();
            self.resources
                .iter()
                .any(|resource| resource.qualified_name() == name)
        })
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
        let entries: Vec<_> = self.catalog().collect();
        strip("explorer-strip")
            .border_r_1()
            .children(entries.into_iter().map(|(ix, entry)| {
                let resource = entry.resource();
                let (glyph, color) = resource_icon(&resource);
                let starts_section = section != entry.section;
                section = entry.section;
                nav_row(ix, resource.qualified_name() == current)
                    .px_0()
                    // As wide as the bar, so that the icon is in the middle.
                    .pr(px(2.))
                    .justify_center()
                    .when(starts_section, |row| row.mt_2())
                    .child(icon(glyph, color))
                    .tooltip(tooltip(entry.label, format!(":{}", entry.alias)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_resource(CATALOG[ix].resource(), None, cx);
                    }))
            }))
    }
}
