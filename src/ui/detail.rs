//! The right pane: describe, YAML or logs of the selected object.

use std::{ops::Range, time::Duration};

use gpui::{
    Context, ListHorizontalSizingBehavior, ScrollStrategy, SharedString, Task,
    UniformListScrollHandle, Window, div, prelude::*, px, rgb, uniform_list,
};

use super::theme;
use crate::k8s::{self, Cluster, ObjectRef};

/// How long a selection has to rest before it is loaded, so that scrolling stays cheap.
const DEBOUNCE: Duration = Duration::from_millis(200);
const LINE_HEIGHT: f32 = 18.0;
/// Longer lines are cut when shown, as shaping them would stall the frame.
const MAX_LINE_CHARS: usize = 2000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Describe,
    Yaml,
    Logs,
}

impl Mode {
    const ALL: [Self; 3] = [Self::Describe, Self::Yaml, Self::Logs];

    fn label(self) -> &'static str {
        match self {
            Self::Describe => "Describe",
            Self::Yaml => "YAML",
            Self::Logs => "Logs",
        }
    }
}

struct Target {
    cluster: Cluster,
    object: ObjectRef,
}

enum Content {
    Text { text: String, longest: usize },
    Loading,
    Error(SharedString),
}

pub struct Detail {
    mode: Mode,
    target: Option<Target>,
    content: Content,
    lines: Vec<SharedString>,
    scroll: UniformListScrollHandle,
    load: Option<Task<()>>,
}

impl Detail {
    pub fn new() -> Self {
        Self {
            mode: Mode::Describe,
            target: None,
            content: Content::Loading,
            lines: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            load: None,
        }
    }

    /// Shows `object`, unless it is already shown.
    pub fn show_object(&mut self, cluster: Cluster, object: ObjectRef, cx: &mut Context<Self>) {
        if self.target.as_ref().is_some_and(|t| t.object == object) {
            return;
        }
        self.target = Some(Target { cluster, object });
        self.load(DEBOUNCE, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        self.load = None;
        self.lines.clear();
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.load(Duration::ZERO, cx);
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(Duration::ZERO, cx);
    }

    pub fn text(&self) -> Option<&str> {
        match &self.content {
            Content::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    pub fn scroll_to(&self, line: usize) {
        let last = self.lines.len().saturating_sub(1);
        self.scroll
            .scroll_to_item_strict(line.min(last), ScrollStrategy::Top);
    }

    pub fn scroll_by(&self, lines: isize) {
        let list = &self.scroll.0.borrow().base_handle;
        let mut offset = list.offset();
        offset.y = (offset.y - px(LINE_HEIGHT * lines as f32)).clamp(-list.max_offset().y, px(0.));
        list.set_offset(offset);
    }

    fn load(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let Some(Target { cluster, object }) = &self.target else {
            return;
        };
        let mode = self.mode;
        if mode == Mode::Logs && !object.resource.has_logs() {
            let message = format!("{} has no logs", object.resource.kind);
            self.load = None;
            self.set_content(Err(message), cx);
            return;
        }
        let (cluster, object) = (cluster.clone(), object.clone());
        self.lines.clear();
        self.content = Content::Loading;
        cx.notify();
        // Replacing the task cancels the previous load.
        self.load = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let result = k8s::spawn(async move {
                match mode {
                    Mode::Describe => cluster.describe(&object).await,
                    Mode::Yaml => cluster.yaml(&object).await,
                    Mode::Logs => cluster.logs(&object).await,
                }
            })
            .await
            .map_err(|error| format!("{error:#}"));
            this.update(cx, |this, cx| this.set_content(result, cx))
                .ok();
        }));
    }

    fn set_content(&mut self, result: Result<String, String>, cx: &mut Context<Self>) {
        self.lines.clear();
        self.content = match result {
            Err(error) => Content::Error(error.into()),
            Ok(text) => {
                self.lines = text.lines().map(display_line).collect();
                let longest = (0..self.lines.len())
                    .max_by_key(|&ix| self.lines[ix].len())
                    .unwrap_or_default();
                Content::Text { text, longest }
            }
        };
        self.scroll_to(match self.mode {
            Mode::Logs => usize::MAX,
            Mode::Describe | Mode::Yaml => 0,
        });
        cx.notify();
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = self
            .target
            .as_ref()
            .map_or_else(SharedString::default, |t| t.object.name.clone().into());
        div()
            .flex_none()
            .h(px(30.))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .children(Mode::ALL.map(|mode| {
                let active = mode == self.mode;
                div()
                    .id(mode.label())
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
                    .when(active, |tab| tab.bg(rgb(theme::ELEVATED)))
                    .hover(|tab| tab.bg(rgb(theme::HOVER)))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
                    .child(mode.label())
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl_2()
                    .truncate()
                    .text_color(rgb(theme::MUTED))
                    .child(title),
            )
    }

    fn render_lines(&self, longest: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        uniform_list(
            "detail-lines",
            self.lines.len(),
            cx.processor(|this, range: Range<usize>, _, _| {
                let highlight = this.mode != Mode::Logs;
                range
                    .map(|ix| render_line(&this.lines[ix], highlight))
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_width_from_item(Some(longest))
        .size_full()
        .font_family(theme::MONO)
        .text_size(px(theme::MONO_SIZE))
        .line_height(px(LINE_HEIGHT))
    }
}

impl Render for Detail {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = |text: SharedString, color: u32| {
            div()
                .id("detail-message")
                .size_full()
                .overflow_y_scroll()
                .p_3()
                .text_color(rgb(color))
                .child(text)
                .into_any_element()
        };
        let body = match &self.content {
            _ if self.target.is_none() => message("Nothing selected".into(), theme::MUTED),
            Content::Loading => message("Loading…".into(), theme::MUTED),
            Content::Error(error) => message(error.clone(), theme::RED),
            Content::Text { .. } if self.lines.is_empty() => {
                message("No output".into(), theme::MUTED)
            }
            Content::Text { longest, .. } => self.render_lines(*longest, cx).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_header(cx))
            .child(div().flex_1().min_h_0().child(body))
    }
}

fn display_line(line: &str) -> SharedString {
    let line = match line.char_indices().nth(MAX_LINE_CHARS) {
        Some((end, _)) => &line[..end],
        None => line,
    };
    line.replace('\t', "    ").into()
}

fn render_line(line: &SharedString, highlight: bool) -> impl IntoElement + use<> {
    let row = div().h(px(LINE_HEIGHT)).px_3().flex().whitespace_nowrap();
    match split_key(line).filter(|_| highlight) {
        Some((key, value)) => row
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(theme::ACCENT))
                    .child(key.to_string()),
            )
            .child(div().flex_none().child(value.to_string())),
        None => row.child(div().flex_none().child(line.clone())),
    }
}

/// Splits a `key: value` line after the colon.
fn split_key(line: &str) -> Option<(&str, &str)> {
    let colon = line
        .match_indices(':')
        .map(|(ix, _)| ix)
        .find(|ix| matches!(line.as_bytes().get(ix + 1), None | Some(b' ')))?;
    let key = line[..colon].trim_start_matches([' ', '-']);
    let is_key = !key.is_empty()
        && key
            .chars()
            .all(|ch| ch.is_alphanumeric() || " -_./()".contains(ch));
    is_key.then(|| line.split_at(colon + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_keys_from_values() {
        assert_eq!(split_key("Name:  web"), Some(("Name:", "  web")));
        assert_eq!(split_key("  - image: a:b"), Some(("  - image:", " a:b")));
        assert_eq!(split_key("spec:"), Some(("spec:", "")));
        assert_eq!(split_key("  http://host:80"), None);
        assert_eq!(split_key("  \"quoted\": 1"), None);
    }

    #[test]
    fn cuts_long_lines_at_character_boundaries() {
        let line = "é".repeat(MAX_LINE_CHARS + 5);
        assert_eq!(display_line(&line).chars().count(), MAX_LINE_CHARS);
    }
}
