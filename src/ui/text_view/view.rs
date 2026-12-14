use std::ops::Range;

use gpui::{
    Context, ElementInputHandler, Entity, ListHorizontalSizingBehavior, MouseButton, SharedString,
    Window, canvas, div, prelude::*, rgb, uniform_list,
};

use super::{Content, EDITOR_CONTEXT, TextView, line::line_height};
use crate::{
    assets::Icon,
    settings,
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
        (Icon::Check, theme::colors().green)
    } else {
        (Icon::Copy, theme::colors().muted)
    };
    let view = view.clone();
    icon_button("copy", glyph, color)
        .tooltip(tooltip("Copy all", ""))
        .on_click(move |_, _, cx| view.update(cx, TextView::copy_all))
}

/// A button that folds or unfolds everything in `view`, if there is something to fold.
pub fn fold_button<T: 'static>(
    view: &Entity<TextView>,
    cx: &mut Context<T>,
) -> Option<impl IntoElement + use<T>> {
    let folds = &view.read(cx).folds;
    let (glyph, label) = if folds.is_any_folded() {
        (Icon::Unfold, "Unfold all")
    } else {
        (Icon::Fold, "Fold all")
    };
    let view = view.clone();
    folds.can_fold_any().then(|| {
        icon_button("fold", glyph, theme::colors().muted)
            .tooltip(tooltip(label, "⇧Z"))
            .on_click(move |_, _, cx| view.update(cx, TextView::toggle_folds))
    })
}

impl TextView {
    fn render_lines(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let sizing = if self.columns().is_some() {
            ListHorizontalSizingBehavior::FitList
        } else {
            ListHorizontalSizingBehavior::Unconstrained
        };
        uniform_list(
            "lines",
            self.rows.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|row| this.render_row(row, cx)).collect()
            }),
        )
        .track_scroll(&self.scroll)
        .with_horizontal_sizing_behavior(sizing)
        .with_width_from_item(Some(self.longest))
        .size_full()
        .py_1()
        .font_family(theme::mono())
        .text_size(theme::scaled(theme::mono_size()))
        .line_height(theme::scaled(line_height()))
    }
}

impl Render for TextView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.going_to_end = false;
        let message = |text: SharedString, color: u32| {
            div()
                .id("message")
                .size_full()
                .overflow_y_scroll()
                .px(theme::scaled(theme::GUTTER))
                .py_2()
                .map(|message| {
                    if color == theme::colors().muted {
                        message.flex().items_center().justify_center()
                    } else {
                        // What went wrong, in the words of the cluster.
                        message
                            .font_family(theme::mono())
                            .text_size(theme::scaled(theme::mono_size()))
                    }
                })
                .text_color(rgb(color))
                .child(text)
                .into_any_element()
        };
        let body = match &self.content {
            Content::Empty => message("Nothing selected".into(), theme::colors().muted),
            Content::Loading => message("Loading…".into(), theme::colors().muted),
            Content::Error(error) => message(error.clone(), theme::colors().red),
            Content::Text(_) if self.lines.is_empty() => {
                message("No output".into(), theme::colors().muted)
            }
            Content::Text(_) => self.render_lines(cx).into_any_element(),
        };
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(body)
            .when(self.wraps, |body| {
                let view = cx.entity();
                // Measured as drawn, and wrapped again after, as the width is only known then.
                body.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), _, cx| {
                            let width = bounds.size.width / settings::layout(cx).zoom;
                            if view.read(cx).width != width {
                                cx.defer(move |cx| {
                                    view.update(cx, |view, cx| view.fit_to(width, cx));
                                });
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            });
        let body = match &self.editing {
            Some(editing) => {
                let focus_handle = editing.focus_handle.clone();
                let view = cx.entity();
                body.key_context(EDITOR_CONTEXT)
                    .track_focus(&focus_handle)
                    .on_action(cx.listener(Self::move_cursor))
                    .on_action(cx.listener(Self::edit_text))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, cx| {
                                let handler = ElementInputHandler::new(bounds, view);
                                window.handle_input(&focus_handle, handler, cx);
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
            }
            None => body,
        };
        let stop_selecting = |this: &mut Self| this.selecting = false;
        div()
            .size_full()
            .flex()
            .flex_col()
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| stop_selecting(this)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| stop_selecting(this)),
            )
            .children(self.render_search(cx))
            .child(body)
    }
}
