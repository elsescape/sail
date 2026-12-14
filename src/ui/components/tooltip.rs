use gpui::{AnyView, App, Context, SharedString, Window, div, prelude::*, rgb};

use crate::ui::theme;

/// A short explanation that appears next to the mouse.
struct Tooltip {
    label: SharedString,
    keys: SharedString,
}

/// Builds a tooltip with an optional shortcut, for use with `.tooltip(…)`.
pub fn tooltip(
    label: impl Into<SharedString>,
    keys: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let (label, keys) = (label.into(), keys.into());
    move |_, cx| {
        let (label, keys) = (label.clone(), keys.clone());
        cx.new(|_| Tooltip { label, keys }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // The margin keeps it clear of the pointer.
        div().pt_1().pl_2().child(
            div()
                .px_2()
                .py_1()
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .bg(rgb(theme::colors().elevated))
                .border_1()
                .border_color(rgb(theme::colors().border))
                .shadow_md()
                .text_size(theme::scaled(12.))
                .text_color(rgb(theme::colors().text))
                .child(self.label.clone())
                .when(!self.keys.is_empty(), |tooltip| {
                    tooltip.child(
                        div()
                            .font_family(theme::mono())
                            .text_color(rgb(theme::colors().muted))
                            .child(self.keys.clone()),
                    )
                }),
        )
    }
}
