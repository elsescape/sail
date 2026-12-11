//! What happened to the selected object.

use gpui::{AnyElement, ClipboardItem, Context, SharedString, div, prelude::*, rgb};

use super::Detail;
use crate::{
    assets::Icon,
    k8s::Event,
    ui::{
        components::{icon, icon_button, tooltip},
        theme,
    },
};

pub(super) const LINE_HEIGHT: f32 = 18.0;

impl Detail {
    /// How many of the events are warnings.
    pub(super) fn warnings(&self) -> usize {
        match &self.events {
            Some(Ok(events)) => events.iter().filter(|event| event.is_warning).count(),
            _ => 0,
        }
    }

    pub(super) fn render_events(&self) -> AnyElement {
        let message = |text: SharedString, color: u32| {
            div()
                .size_full()
                .p(theme::scaled(theme::GUTTER))
                .text_color(rgb(color))
                .child(text)
                .into_any_element()
        };
        let events = match &self.events {
            _ if self.target.is_none() => return message("".into(), theme::MUTED),
            None => return message("Loading…".into(), theme::MUTED),
            Some(Err(error)) => return message(format!("{error:#}").into(), theme::RED),
            Some(Ok(events)) if events.is_empty() => {
                return message("No recent events".into(), theme::MUTED);
            }
            Some(Ok(events)) => events,
        };
        div()
            .id("events")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.events_scroll)
            .children(events.iter().map(render_event))
            .into_any_element()
    }

    /// A button that copies every event.
    pub(super) fn render_copy_events(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        icon_button("copy-events", Icon::Copy, theme::MUTED)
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
        (Icon::Alert, theme::YELLOW)
    } else {
        (Icon::Info, theme::MUTED)
    };
    let muted = |text: String| div().flex_none().text_color(rgb(theme::MUTED)).child(text);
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
                    theme::YELLOW
                } else {
                    theme::TEXT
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
        .border_color(rgb(theme::BORDER))
        .line_height(theme::scaled(LINE_HEIGHT))
        .font_family(theme::MONO)
        .text_size(theme::scaled(theme::MONO_SIZE))
        .child(title)
        .child(
            div()
                .truncate()
                .text_color(rgb(theme::MUTED))
                .child(event.object.clone()),
        )
        .child(div().w_full().child(event.message.clone()))
}
