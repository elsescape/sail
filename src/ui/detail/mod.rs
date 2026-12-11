//! The right pane: describe, YAML or logs of the selected object.

mod highlight;
mod line;
mod view;

use std::time::Duration;

use gpui::{Context, ScrollStrategy, SharedString, Task, UniformListScrollHandle, px};

use self::line::{LINE_HEIGHT, display_line};
use crate::k8s::{self, Cluster, ObjectRef};

/// How long a selection has to rest before it is loaded, so that scrolling stays cheap.
const DEBOUNCE: Duration = Duration::from_millis(200);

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
        if !object.resource.has_logs() && self.mode == Mode::Logs {
            self.mode = Mode::Describe;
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
}
