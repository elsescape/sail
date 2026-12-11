//! The right pane: describe, YAML or logs of the selected object.

mod highlight;
mod line;
mod selection;
mod view;

use std::time::Duration;

use gpui::{
    ClipboardItem, Context, ScrollStrategy, SharedString, Task, UniformListScrollHandle, px,
};

use self::{
    line::{LINE_HEIGHT, display_line},
    selection::{Position, Selection},
};
use crate::k8s::{self, Cluster, ObjectRef};

/// How long a selection has to rest before it is loaded, so that scrolling stays cheap.
const DEBOUNCE: Duration = Duration::from_millis(200);
/// How long the copy button confirms that it worked.
const COPIED_NOTICE: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Describe,
    Yaml,
    /// The decoded data of a secret.
    Decoded,
    Logs,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Describe => "Describe",
            Self::Yaml => "YAML",
            Self::Decoded => "Decoded",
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
    selection: Option<Selection>,
    /// Whether the mouse button is held to select.
    selecting: bool,
    /// Set while the copy button shows that it worked.
    copied: Option<Task<()>>,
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
            selection: None,
            selecting: false,
            copied: None,
        }
    }

    /// Shows `object`, unless it is already shown.
    pub fn show_object(&mut self, cluster: Cluster, object: ObjectRef, cx: &mut Context<Self>) {
        if self.target.as_ref().is_some_and(|t| t.object == object) {
            return;
        }
        self.target = Some(Target { cluster, object });
        // Secret values only appear when asked for, not by moving through a list.
        if !self.supports(self.mode) || self.mode == Mode::Decoded {
            self.mode = Mode::Describe;
        }
        self.load(DEBOUNCE, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        self.load = None;
        self.content = Content::Loading;
        self.clear_lines();
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.supports(mode) {
            self.mode = mode;
            self.load(Duration::ZERO, cx);
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(Duration::ZERO, cx);
    }

    /// The modes that make sense for the object shown.
    fn modes(&self) -> &'static [Mode] {
        match &self.target {
            Some(target) if target.object.resource.has_logs() => {
                &[Mode::Describe, Mode::Yaml, Mode::Logs]
            }
            Some(target) if target.object.resource.is_secret() => {
                &[Mode::Describe, Mode::Yaml, Mode::Decoded]
            }
            _ => &[Mode::Describe, Mode::Yaml],
        }
    }

    /// Whether `mode` makes sense for the object shown.
    pub fn supports(&self, mode: Mode) -> bool {
        self.modes().contains(&mode)
    }

    fn text(&self) -> Option<&str> {
        match &self.content {
            Content::Text { text, .. } => Some(text),
            Content::Error(error) => Some(error),
            Content::Loading => None,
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
        let (cluster, object) = (cluster.clone(), object.clone());
        self.clear_lines();
        self.content = Content::Loading;
        cx.notify();
        // Replacing the task cancels the previous load.
        self.load = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let result = k8s::spawn(async move {
                match mode {
                    Mode::Describe => cluster.describe(&object).await,
                    Mode::Yaml => cluster.yaml(&object).await,
                    Mode::Decoded => cluster.decode_secret(&object).await,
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
        self.clear_lines();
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
            Mode::Describe | Mode::Yaml | Mode::Decoded => 0,
        });
        cx.notify();
    }

    fn clear_lines(&mut self) {
        self.lines.clear();
        self.selection = None;
        self.selecting = false;
    }

    /// Starts selecting at `position`: by character, or by word or line on repeated clicks.
    fn start_selection(&mut self, position: Position, clicks: usize, cx: &mut Context<Self>) {
        let Some(position) = self.existing(position) else {
            return;
        };
        self.selecting = clicks == 1;
        self.selection = Some(match clicks {
            1 => Selection::at(position),
            2 => Selection::word(&self.lines, position),
            _ => Selection::line(&self.lines, position.line),
        });
        cx.notify();
    }

    fn extend_selection(&mut self, position: Position, cx: &mut Context<Self>) {
        if let Some(position) = self.existing(position) {
            self.selection
                .get_or_insert(Selection::at(position))
                .extend_to(position);
            cx.notify();
        }
    }

    /// Moves a position from an earlier frame into the text there is now.
    fn existing(&self, position: Position) -> Option<Position> {
        let line = self.lines.get(position.line)?;
        Some(Position {
            offset: line.floor_char_boundary(position.offset),
            ..position
        })
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection = Some(Selection::all(&self.lines));
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selection = None;
        cx.notify();
    }

    pub fn selected_text(&self) -> Option<String> {
        let selection = self.selection.filter(|selection| !selection.is_empty())?;
        Some(selection.text(&self.lines))
    }

    /// Copies everything, including what is cut off from long lines.
    pub fn copy_all(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.text() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        self.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_NOTICE).await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, prelude::*};

    #[gpui::test]
    fn selects_and_copies_text(cx: &mut TestAppContext) {
        let detail = cx.new(|_| Detail::new());
        detail.update(cx, |detail, cx| {
            detail.set_content(Ok("Name: web\nPort: 80\n".into()), cx);
            let at = |line, offset| Position { line, offset };
            detail.start_selection(at(0, 6), 1, cx);
            assert_eq!(detail.selected_text(), None);
            // Past the end, as when the text changed while dragging.
            detail.extend_selection(at(1, 99), cx);
            assert_eq!(detail.selected_text().as_deref(), Some("web\nPort: 80"));

            detail.copy_all(cx);
            detail.set_content(Ok("Name: api".into()), cx);
            assert_eq!(detail.selected_text(), None);
            detail.start_selection(at(1, 0), 2, cx);
            assert_eq!(detail.selected_text(), None);
        });
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some("Name: web\nPort: 80\n"));
    }

    #[gpui::test]
    fn offers_logs_only_where_there_are_some(cx: &mut TestAppContext) {
        let detail = cx.new(|_| Detail::new());
        detail.update(cx, |detail, cx| {
            detail.set_mode(Mode::Logs, cx);
            assert!(detail.mode == Mode::Describe);
        });
    }
}
