use gpui::{Context, SharedString, Window, div, prelude::*, rgb};

use super::{Manifest, editor::Editor};
use crate::{
    assets::Icon,
    ui::{
        commands::{CloseEditor, SaveEdit},
        components::{icon, icon_button, tooltip},
        theme,
    },
};

impl Manifest {
    /// What is being edited, if anything.
    pub fn editor_title(&self, cx: &gpui::App) -> Option<SharedString> {
        Some(self.editor.as_ref()?.title(cx))
    }

    /// Buttons that end editing.
    pub fn editor_buttons(&self) -> Option<impl IntoElement + use<>> {
        Some(self.editor.as_ref()?.buttons())
    }
}

impl Editor {
    fn title(&self, cx: &gpui::App) -> SharedString {
        let marker = if self.text.read(cx).is_changed() {
            " •"
        } else {
            ""
        };
        let object = &self.object;
        format!("{}/{}{marker}", object.resource.plural, object.name).into()
    }

    fn buttons(&self) -> impl IntoElement + use<> {
        let save = if self.is_saving {
            icon(Icon::Loader, theme::colors().yellow)
                .mx_1()
                .into_any_element()
        } else {
            icon_button("save", Icon::Check, theme::colors().green)
                .tooltip(tooltip("Save", "⌘S"))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(SaveEdit), cx))
                .into_any_element()
        };
        let cancel = icon_button("cancel", Icon::Close, theme::colors().red)
            .tooltip(tooltip("Cancel", "esc"))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(CloseEditor), cx));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .child(save)
            .child(cancel)
    }

    /// Why the changes cannot be saved.
    fn render_error(&self) -> Option<impl IntoElement + use<>> {
        let error = self.error.clone()?;
        Some(
            div()
                .id("edit-error")
                .flex_none()
                .max_h(theme::scaled(120.))
                .overflow_y_scroll()
                .px(theme::scaled(theme::GUTTER))
                .py_1()
                .bg(rgb(theme::colors().elevated))
                .font_family(theme::mono())
                .text_size(theme::scaled(theme::mono_size()))
                .text_color(rgb(theme::colors().red))
                .child(error),
        )
    }
}

impl Render for Manifest {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(self.editor.as_ref().and_then(Editor::render_error))
            .child(div().flex_1().min_h_0().child(self.text().clone()))
    }
}
