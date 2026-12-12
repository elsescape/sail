use gpui::{Div, ElementId, SharedString, Stateful, div, prelude::*, rgb};

use super::icon;
use crate::{assets::Icon, ui::theme};

/// One of the things that a pane can show.
pub fn tab(
    id: impl Into<ElementId>,
    glyph: Icon,
    title: SharedString,
    selected: bool,
) -> Stateful<Div> {
    let color = if selected {
        theme::ACCENT
    } else {
        theme::MUTED
    };
    div()
        .id(id)
        .h(theme::scaled(22.))
        .min_w_0()
        .max_w(theme::scaled(220.))
        .px(theme::scaled(theme::TAB_PADDING))
        .flex()
        .items_center()
        .gap_2()
        .rounded_md()
        .cursor_pointer()
        .map(|tab| {
            if selected {
                tab.bg(rgb(theme::ELEVATED)).text_color(rgb(theme::TEXT))
            } else {
                tab.text_color(rgb(theme::MUTED))
                    .hover(|tab| tab.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT)))
            }
        })
        .child(icon(glyph, color))
        .child(div().min_w_0().truncate().child(title))
}

/// The keys that do something, printed small, such as beside the title of a tab they open.
///
/// Modifiers such as `⌘` are set a little apart from the key, which they would crowd otherwise.
pub fn key_hint(keys: impl Into<SharedString>) -> Div {
    let keys: SharedString = keys.into();
    let key = keys.trim_start_matches(MODIFIERS);
    let modifiers = keys[..keys.len() - key.len()].chars().map(String::from);
    let parts = modifiers.chain((!key.is_empty()).then(|| key.to_string()));
    div()
        .flex_none()
        .h(theme::scaled(16.))
        .min_w(theme::scaled(16.))
        .px(theme::scaled(3.))
        .flex()
        .items_center()
        .justify_center()
        .gap(theme::scaled(2.))
        .rounded_sm()
        .bg(rgb(theme::HOVER))
        .text_size(theme::scaled(11.))
        .text_color(rgb(theme::TEXT))
        .children(parts)
}

const MODIFIERS: [char; 4] = ['⌘', '⇧', '⌃', '⌥'];
