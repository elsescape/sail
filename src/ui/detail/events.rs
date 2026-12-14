//! What happened to the selected object.

use anyhow::Result;
use gpui::{
    AnyElement, ClipboardItem, Context, Empty, Pixels, SharedString, Window, div, list, prelude::*,
    px, rgb,
};

use super::Detail;
use crate::{
    assets::Icon,
    k8s::Event,
    ui::{
        components::{icon, icon_button, tooltip},
        theme,
    },
};

pub(super) fn line_height() -> f32 {
    18.0 * theme::mono_scale()
}
/// About how high an event is, until it has been drawn.
const EVENT_HEIGHT: Pixels = px(80.);
/// How far beyond the edges of the pane events are drawn.
pub(super) const OVERDRAW: Pixels = px(400.);

impl Detail {
    /// How many of the events are warnings.
    pub(super) fn warnings(&self) -> usize {
        match &self.events {
            Some(Ok(events)) => events.iter().filter(|event| event.is_warning).count(),
            _ => 0,
        }
    }

    pub(super) fn show_events(&mut self, events: Result<Vec<Event>>) {
        if let (Some(Ok(shown)), Ok(new)) = (&self.events, &events)
            && shown == new
        {
            return;
        }
        let top = self.events_list.logical_scroll_top();
        let count = events.as_ref().map_or(0, Vec::len);
        self.events_list
            .reset_with_uniform_height(count, EVENT_HEIGHT);
        self.events_list.scroll_to(top);
        self.events = Some(events);
    }

    pub(super) fn render_events(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.events_rem != window.rem_size() {
            self.events_rem = window.rem_size();
            self.events_list.remeasure();
        }
        let message = |text: SharedString, color: u32| {
            div()
                .size_full()
                .p(theme::scaled(theme::GUTTER))
                // What went wrong, in the words of the cluster.
                .when(color == theme::colors().red, |message| {
                    message
                        .font_family(theme::mono())
                        .text_size(theme::scaled(theme::mono_size()))
                })
                .text_color(rgb(color))
                .child(text)
                .into_any_element()
        };
        match &self.events {
            _ if self.target.is_none() => return message("".into(), theme::colors().muted),
            None => return message("Loading…".into(), theme::colors().muted),
            Some(Err(error)) => return message(format!("{error:#}").into(), theme::colors().red),
            Some(Ok(events)) if events.is_empty() => {
                return message("No recent events".into(), theme::colors().muted);
            }
            Some(Ok(_)) => {}
        }
        list(
            self.events_list.clone(),
            cx.processor(|this, ix: usize, _, _| {
                let events = this.events.as_ref().and_then(|events| events.as_ref().ok());
                match events.and_then(|events| events.get(ix)) {
                    Some(event) => render_event(event).into_any_element(),
                    None => Empty.into_any_element(),
                }
            }),
        )
        .size_full()
        .into_any_element()
    }

    /// A button that copies every event.
    pub(super) fn render_copy_events(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        icon_button("copy-events", Icon::Copy, theme::colors().muted)
            .tooltip(tooltip("Copy all", ""))
            .on_click(cx.listener(|this, _, _, cx| this.copy_events(cx)))
    }

    pub fn copy_events(&self, cx: &mut Context<Self>) {
        if let Some(Ok(events)) = &self.events {
            let lines: Vec<_> = events.iter().map(Event::to_string).collect();
            cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\n")));
        }
    }
}

fn render_event(event: &Event) -> impl IntoElement + use<> {
    let (glyph, color) = if event.is_warning {
        (Icon::Alert, theme::colors().yellow)
    } else {
        (Icon::Info, theme::colors().muted)
    };
    let muted = |text: String| {
        div()
            .flex_none()
            .text_color(rgb(theme::colors().muted))
            .child(text)
    };
    let title = div()
        .flex()
        .items_center()
        .gap_2()
        .child(icon(glyph, color))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(rgb(if event.is_warning {
                    theme::colors().yellow
                } else {
                    theme::colors().text
                }))
                .child(event.reason.clone()),
        )
        .when(event.count > 1, |title| {
            title.child(muted(format!("×{}", event.count)))
        })
        .child(div().flex_1())
        .children(event.age().map(muted));
    div()
        .w_full()
        .px(theme::scaled(theme::GUTTER))
        .py_2()
        .flex()
        .flex_col()
        .gap_1()
        .border_b_1()
        .border_color(rgb(theme::colors().border))
        .line_height(theme::scaled(line_height()))
        .font_family(theme::mono())
        .text_size(theme::scaled(theme::mono_size()))
        .child(title)
        .child(
            div()
                .truncate()
                .text_color(rgb(theme::colors().muted))
                .child(event.object.clone()),
        )
        .child(div().w_full().child(event.message.clone()))
}
