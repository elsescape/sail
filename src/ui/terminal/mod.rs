//! A terminal that runs one program.

mod colors;
mod element;
mod input_handler;
mod keys;
mod process;

use std::{
    borrow::Cow,
    process::ExitStatus,
    time::{Duration, Instant},
};

use alacritty_terminal::{
    event::Event,
    grid::{Dimensions, Scroll},
    index::{Point as GridPoint, Side},
    selection::{Selection, SelectionType},
    term::{TermMode, viewport_to_point},
};
use gpui::{
    App, Bounds, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, KeyBinding,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollEvent, Size,
    Task, Window, div, prelude::*, rgb,
};

use self::element::TerminalElement;
pub use self::process::Process;
use super::{
    commands::{CopySelection, SelectAll},
    components::text_input::Paste,
    theme,
};

pub const KEY_CONTEXT: &str = "Terminal";
fn line_height() -> f32 {
    16.0 * theme::mono_scale()
}
/// A shell that ends this soon after the user types something was most likely told to.
const EXIT_TIME: Duration = Duration::from_secs(2);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("cmd-v", Paste, Some(KEY_CONTEXT))]);
}

/// Emitted when there is nothing left to see: the program is done, and any error has been read.
pub struct Closed;

/// Where the grid of characters was last drawn.
#[derive(Clone, Copy)]
struct Placement {
    bounds: Bounds<Pixels>,
    cell: Size<Pixels>,
}

pub struct Terminal {
    focus_handle: FocusHandle,
    process: Process,
    /// How the program ended, if it has.
    ended: Option<ExitStatus>,
    typed_at: Option<Instant>,
    /// Text that an input method is still composing.
    composing: String,
    selecting: bool,
    /// The part of a line scrolled so far, as trackpads scroll by less.
    scrolled: f32,
    placement: Option<Placement>,
    cursor: Option<Bounds<Pixels>>,
    _events: Task<()>,
}

impl EventEmitter<Closed> for Terminal {}

impl Terminal {
    pub fn new(mut process: Process, cx: &mut Context<Self>) -> Self {
        let mut events = process.take_events();
        let events = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                if this
                    .update(cx, |this, cx| this.handle_event(event, cx))
                    .is_err()
                {
                    return;
                }
            }
        });
        Self {
            focus_handle: cx.focus_handle(),
            process,
            ended: None,
            typed_at: None,
            composing: String::new(),
            selecting: false,
            scrolled: 0.0,
            placement: None,
            cursor: None,
            _events: events,
        }
    }

    pub fn is_running(&self) -> bool {
        self.ended.is_none()
    }

    fn handle_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            // Answers to questions from the program, such as where the cursor is.
            Event::PtyWrite(text) => self.process.write(text.into_bytes()),
            Event::ChildExit(status) => {
                self.ended = Some(status);
                // Its exit code is that of the last command, so it says little about the shell.
                let told_to = self.typed_at.is_some_and(|at| at.elapsed() < EXIT_TIME);
                if status.success() || told_to {
                    cx.emit(Closed);
                }
                cx.notify();
            }
            Event::Wakeup => cx.notify(),
            // Without saying how.
            Event::Exit if self.is_running() => cx.emit(Closed),
            // What runs in a cluster has no business with the clipboard or the window.
            _ => {}
        }
    }

    /// Sends what the user typed.
    fn type_bytes(&mut self, bytes: impl Into<Cow<'static, [u8]>>, cx: &mut Context<Self>) {
        if !self.is_running() {
            return;
        }
        self.typed_at = Some(Instant::now());
        {
            let mut term = self.process.term().lock();
            term.scroll_display(Scroll::Bottom);
            term.selection = None;
        }
        self.process.write(bytes);
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // These keys are for the input method.
        if !self.composing.is_empty() {
            return;
        }
        let keystroke = &event.keystroke;
        if !self.is_running() {
            if matches!(keystroke.key.as_str(), "enter" | "escape") {
                cx.emit(Closed);
                cx.stop_propagation();
            }
            return;
        }
        let scroll = match keystroke.key.as_str() {
            "pageup" => Some(Scroll::PageUp),
            "pagedown" => Some(Scroll::PageDown),
            _ => None,
        };
        if let Some(scroll) = scroll.filter(|_| keystroke.modifiers.shift) {
            self.process.term().lock().scroll_display(scroll);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let mode = *self.process.term().lock().mode();
        // Anything else is text, and arrives through the input handler. Not if the key is held
        // though, as macOS would offer accents instead of repeating it.
        let held = || {
            let modifiers = &keystroke.modifiers;
            let is_text = event.is_held && !modifiers.control && !modifiers.platform;
            let text = keystroke.key_char.as_ref().filter(|_| is_text)?;
            Some(text.clone().into_bytes())
        };
        if let Some(bytes) = keys::to_bytes(keystroke, mode).or_else(held) {
            self.type_bytes(bytes, cx);
            cx.stop_propagation();
        }
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let mode = *self.process.term().lock().mode();
            let bytes = keys::pasted(&text, mode.contains(TermMode::BRACKETED_PASTE));
            self.type_bytes(bytes, cx);
        }
    }

    fn copy(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<Self>) {
        let selected = self.process.term().lock().selection_to_string();
        if let Some(text) = selected.filter(|text| !text.is_empty()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        let mut term = self.process.term().lock();
        let start = GridPoint::new(term.topmost_line(), alacritty_terminal::index::Column(0));
        let end = GridPoint::new(term.bottommost_line(), term.last_column());
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(end, Side::Right);
        term.selection = Some(selection);
        drop(term);
        cx.notify();
    }

    /// The character at a position in the window, and the half of it.
    fn grid_point(&self, position: Point<Pixels>) -> Option<(GridPoint, Side)> {
        let Placement { bounds, cell } = self.placement?;
        let term = self.process.term().lock();
        let x = ((position.x - bounds.left()) / cell.width).max(0.0);
        let y = ((position.y - bounds.top()) / cell.height).max(0.0);
        let column = (x as usize).min(term.last_column().0);
        let line = (y as usize).min(term.screen_lines() - 1);
        let side = if x - column as f32 > 0.5 {
            Side::Right
        } else {
            Side::Left
        };
        let point = GridPoint::new(line, alacritty_terminal::index::Column(column));
        let offset = term.grid().display_offset();
        Some((viewport_to_point(offset, point), side))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((point, side)) = self.grid_point(event.position) else {
            return;
        };
        let kind = match event.click_count {
            1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        self.selecting = true;
        self.process.term().lock().selection = Some(Selection::new(kind, point, side));
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        if let Some((point, side)) = self.grid_point(event.position) {
            if let Some(selection) = &mut self.process.term().lock().selection {
                selection.update(point, side);
            }
            cx.notify();
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(Placement { cell, .. }) = self.placement else {
            return;
        };
        self.scrolled += event.delta.pixel_delta(cell.height).y / cell.height;
        let lines = self.scrolled.trunc();
        self.scrolled -= lines;
        let lines = lines as i32;
        if lines == 0 {
            return;
        }
        let mode = *self.process.term().lock().mode();
        if mode.contains(TermMode::ALT_SCREEN) {
            // Programs such as less have nothing to scroll back to, but know the arrow keys.
            let arrow = keys::arrow(lines > 0, mode);
            self.process
                .write(arrow.repeat(lines.unsigned_abs() as usize));
        } else {
            self.process
                .term()
                .lock()
                .scroll_display(Scroll::Delta(lines));
        }
        cx.notify();
    }
}

impl Focusable for Terminal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Terminal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ended = self.ended.map(|status| {
            let code = status.code().map_or_else(
                || "it was stopped".into(),
                |code| format!("exit code {code}"),
            );
            div()
                .flex_none()
                .pt_1()
                .text_color(rgb(theme::colors().yellow))
                .child(format!("The shell ended: {code}. Press ⏎ to close."))
        });
        div()
            .id("terminal")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .px(theme::scaled(theme::GUTTER))
            .py_1()
            .flex()
            .flex_col()
            .cursor_text()
            .font_family(theme::mono())
            .text_size(theme::scaled(theme::mono_size()))
            .line_height(theme::scaled(line_height()))
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::select_all))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .on_scroll(cx.listener(Self::scroll))
            .child(div().flex_1().min_h_0().child(TerminalElement(cx.entity())))
            .children(ended)
    }
}
