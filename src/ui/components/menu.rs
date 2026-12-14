//! A menu at the mouse, for what can be done to what was clicked.

use gpui::{
    Action, App, Context, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton, Pixels,
    Point, SharedString, Window, anchored, div, prelude::*, px, rgb,
};

use super::{
    icon,
    picker::{Cancel, Confirm, SelectNext, SelectPrevious},
};
use crate::{assets::Icon, ui::theme};

const KEY_CONTEXT: &str = "Menu";
const ROW_HEIGHT: f32 = 26.0;
/// How close to the edge of the window it may be.
const MARGIN: Pixels = px(8.);

pub fn bind_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("enter", Confirm, context),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("down", SelectNext, context),
        KeyBinding::new("up", SelectPrevious, context),
    ]);
}

pub struct MenuEntry {
    pub icon: Icon,
    pub label: SharedString,
    /// The shortcut that does the same.
    pub keys: SharedString,
    pub color: u32,
    pub action: Box<dyn Action>,
}

impl Clone for MenuEntry {
    fn clone(&self) -> Self {
        Self {
            icon: self.icon,
            label: self.label.clone(),
            keys: self.keys.clone(),
            color: self.color,
            action: self.action.boxed_clone(),
        }
    }
}

/// What to show a menu of, and where.
#[derive(Clone)]
pub struct MenuRequest {
    pub position: Point<Pixels>,
    /// Those that belong together are in a group.
    pub groups: Vec<Vec<MenuEntry>>,
}

pub enum MenuEvent {
    Chosen(Box<dyn Action>),
    Dismissed,
}

pub struct Menu {
    focus_handle: FocusHandle,
    position: Point<Pixels>,
    entries: Vec<MenuEntry>,
    /// The positions of entries that have a line above them.
    starts: Vec<usize>,
    selected: Option<usize>,
}

impl EventEmitter<MenuEvent> for Menu {}

impl Menu {
    pub fn new(request: MenuRequest, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        cx.on_blur(&focus_handle, window, |_, _, cx| {
            cx.emit(MenuEvent::Dismissed);
        })
        .detach();
        let mut entries = Vec::new();
        let mut starts = Vec::new();
        for group in request.groups {
            if !group.is_empty() && !entries.is_empty() {
                starts.push(entries.len());
            }
            entries.extend(group);
        }
        Self {
            focus_handle,
            position: request.position,
            entries,
            starts,
            selected: None,
        }
    }

    fn choose(&self, ix: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get(ix) {
            cx.emit(MenuEvent::Chosen(entry.action.boxed_clone()));
        }
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.selected {
            self.choose(ix, cx);
        }
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(MenuEvent::Dismissed);
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        let next = self.selected.map_or(0, |ix| ix + 1);
        self.selected = Some(next % self.entries.len().max(1));
        cx.notify();
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.entries.len().max(1);
        self.selected = Some((self.selected.unwrap_or(0) + count - 1) % count);
        cx.notify();
    }

    fn render_entry(&self, ix: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let entry = &self.entries[ix];
        div()
            .id(ix)
            .h(theme::scaled(ROW_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .when(self.selected == Some(ix), |row| {
                row.bg(rgb(theme::colors().selected))
            })
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                if *hovered {
                    this.selected = Some(ix);
                } else if this.selected == Some(ix) {
                    this.selected = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.choose(ix, cx)))
            .child(icon(entry.icon, entry.color))
            .child(
                div()
                    .flex_1()
                    .text_color(rgb(if entry.color == theme::colors().red {
                        entry.color
                    } else {
                        theme::colors().text
                    }))
                    .child(entry.label.clone()),
            )
            .child(
                div()
                    .pl_4()
                    .font_family(theme::mono())
                    .text_size(theme::scaled(11.))
                    .text_color(rgb(theme::colors().muted))
                    .child(entry.keys.clone()),
            )
    }
}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = Vec::new();
        for ix in 0..self.entries.len() {
            if self.starts.contains(&ix) {
                let line = div().h(px(1.)).my_1().bg(rgb(theme::colors().border));
                rows.push(line.into_any_element());
            }
            rows.push(self.render_entry(ix, cx).into_any_element());
        }
        anchored()
            .position(self.position)
            .snap_to_window_with_margin(MARGIN)
            .child(
                div()
                    .key_context(KEY_CONTEXT)
                    .track_focus(&self.focus_handle)
                    .min_w(theme::scaled(220.))
                    .p_1()
                    .flex()
                    .flex_col()
                    .bg(rgb(theme::colors().elevated))
                    .border_1()
                    .border_color(rgb(theme::colors().border))
                    .rounded_lg()
                    .shadow_lg()
                    .occlude()
                    .on_action(cx.listener(Self::confirm))
                    .on_action(cx.listener(Self::cancel))
                    .on_action(cx.listener(Self::select_next))
                    .on_action(cx.listener(Self::select_previous))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(MenuEvent::Dismissed)))
                    .children(rows),
            )
    }
}
