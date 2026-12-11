//! A scrollable block of text that can be selected and copied.

mod highlight;
mod line;
mod selection;
mod view;

use std::time::Duration;

use anyhow::Result;
use gpui::{
    App, ClipboardItem, Context, ScrollStrategy, SharedString, Task, UniformListScrollHandle, px,
};

pub use self::view::copy_button;
use self::{
    line::{LINE_HEIGHT, display_line},
    selection::{Position, Selection},
};
use crate::{k8s, settings};

/// How long a selected object has to rest before it is loaded, so that moving through a list stays
/// cheap.
pub const DEBOUNCE: Duration = Duration::from_millis(200);
/// How long the copy button confirms that it worked.
const COPIED_NOTICE: Duration = Duration::from_millis(1500);

/// How the text is colored, and which end of it matters.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    /// Lines of `key: value`, read from the top.
    Fields,
    /// Log lines, the newest of which are at the bottom.
    Logs,
}

enum Content {
    Empty,
    Loading,
    Text { text: String, longest: usize },
    Error(SharedString),
}

pub struct TextView {
    syntax: Syntax,
    content: Content,
    lines: Vec<SharedString>,
    scroll: UniformListScrollHandle,
    loading: Option<Task<()>>,
    selection: Option<Selection>,
    /// Whether the mouse button is held to select.
    selecting: bool,
    /// Set while the copy button shows that it worked.
    copied: Option<Task<()>>,
}

impl TextView {
    pub fn new(syntax: Syntax) -> Self {
        Self {
            syntax,
            content: Content::Empty,
            lines: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            loading: None,
            selection: None,
            selecting: false,
            copied: None,
        }
    }

    /// Shows the text that `fetch` resolves to, in place of what is being loaded now.
    pub fn load(
        &mut self,
        delay: Duration,
        fetch: impl Future<Output = Result<String>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.set_content(Content::Loading, cx);
        self.loading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let result = k8s::spawn(fetch).await;
            this.update(cx, |this, cx| this.show(result, cx)).ok();
        }));
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.loading = None;
        self.set_content(Content::Empty, cx);
    }

    fn show(&mut self, result: Result<String>, cx: &mut Context<Self>) {
        match result {
            Err(error) => self.set_content(Content::Error(format!("{error:#}").into()), cx),
            Ok(text) => {
                let lines: Vec<_> = text.lines().map(display_line).collect();
                let longest = (0..lines.len())
                    .max_by_key(|&ix| lines[ix].len())
                    .unwrap_or_default();
                self.set_content(Content::Text { text, longest }, cx);
                self.lines = lines;
                self.scroll_to(match self.syntax {
                    Syntax::Fields => 0,
                    Syntax::Logs => usize::MAX,
                });
            }
        }
    }

    fn set_content(&mut self, content: Content, cx: &mut Context<Self>) {
        self.content = content;
        self.lines.clear();
        self.selection = None;
        self.selecting = false;
        cx.notify();
    }

    fn text(&self) -> Option<&str> {
        match &self.content {
            Content::Text { text, .. } => Some(text),
            Content::Error(error) => Some(error),
            Content::Empty | Content::Loading => None,
        }
    }

    pub fn scroll_to(&self, line: usize) {
        let last = self.lines.len().saturating_sub(1);
        self.scroll
            .scroll_to_item_strict(line.min(last), ScrollStrategy::Top);
    }

    pub fn scroll_by(&self, lines: isize, cx: &App) {
        let list = &self.scroll.0.borrow().base_handle;
        let mut offset = list.offset();
        let distance = LINE_HEIGHT * settings::layout(cx).zoom * lines as f32;
        offset.y = (offset.y - px(distance)).clamp(-list.max_offset().y, px(0.));
        list.set_offset(offset);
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
        let view = cx.new(|_| TextView::new(Syntax::Fields));
        view.update(cx, |view, cx| {
            view.show(Ok("Name: web\nPort: 80\n".into()), cx);
            let at = |line, offset| Position { line, offset };
            view.start_selection(at(0, 6), 1, cx);
            assert_eq!(view.selected_text(), None);
            // Past the end, as when the text changed while dragging.
            view.extend_selection(at(1, 99), cx);
            assert_eq!(view.selected_text().as_deref(), Some("web\nPort: 80"));

            view.copy_all(cx);
            view.show(Ok("Name: api".into()), cx);
            assert_eq!(view.selected_text(), None);
            view.start_selection(at(1, 0), 2, cx);
            assert_eq!(view.selected_text(), None);
        });
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some("Name: web\nPort: 80\n"));
    }
}
