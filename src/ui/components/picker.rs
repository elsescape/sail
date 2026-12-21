//! A popup that filters a list of choices as the user types.

use std::cmp::Reverse;

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton,
    ScrollStrategy, SharedString, UniformListScrollHandle, Window, actions, div, prelude::*, px,
    rgb, rgba, uniform_list,
};

use super::{
    fuzzy, icon,
    text_input::{self, TextInput},
};
use crate::{assets::Icon, ui::theme};

actions!(picker, [Confirm, Cancel, SelectNext, SelectPrevious]);

const KEY_CONTEXT: &str = "Picker";
const ROW_HEIGHT: f32 = 28.0;
const MAX_ROWS: usize = 14;

pub fn bind_keys(cx: &mut App) {
    let context = Some(text_input::KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("enter", Confirm, context),
        KeyBinding::new("tab", Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("down", SelectNext, context),
        KeyBinding::new("ctrl-n", SelectNext, context),
        KeyBinding::new("up", SelectPrevious, context),
        KeyBinding::new("ctrl-p", SelectPrevious, context),
    ]);
}

#[derive(Clone, Default)]
pub struct PickerItem {
    /// Drawn before the title, in the given color.
    pub icon: Option<(Icon, u32)>,
    pub title: SharedString,
    pub detail: SharedString,
    /// The shortcut shown at the end of the row.
    pub keys: SharedString,
    /// Other names this item can be found by.
    pub aliases: Vec<String>,
    /// Whether the title and detail are names, rather than words of the app.
    pub is_name: bool,
}

pub enum PickerEvent {
    /// The item at `ix` was chosen. `argument` is the second word typed, if the picker takes one.
    Confirmed {
        ix: usize,
        argument: Option<String>,
    },
    Dismissed,
    /// What was typed was chosen, rather than an item.
    Typed(String),
}

/// Where a row of what was typed is among the matches.
const TYPED: usize = usize::MAX;

pub struct Picker {
    input: Entity<TextInput>,
    items: Vec<PickerItem>,
    matches: Vec<usize>,
    selected: usize,
    takes_argument: bool,
    /// The detail of a last row of what was typed, if it can be chosen as it is.
    typed: Option<SharedString>,
    status: SharedString,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<PickerEvent> for Picker {}

impl Picker {
    pub fn new(
        placeholder: &'static str,
        items: Vec<PickerItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(placeholder, cx));
        window.focus(&input.focus_handle(cx), cx);
        cx.subscribe(&input, |this, _, _: &text_input::Changed, cx| {
            this.update_matches(cx);
        })
        .detach();
        Self {
            input,
            matches: (0..items.len()).collect(),
            items,
            selected: 0,
            takes_argument: false,
            typed: None,
            status: "No matches".into(),
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// Treats the second word typed as an argument, as in `pods kube-system`.
    #[must_use]
    pub fn with_argument(mut self) -> Self {
        self.takes_argument = true;
        self
    }

    /// Lets what is typed be chosen as it is, from a last row with this detail.
    pub fn set_typed(&mut self, detail: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.typed = Some(detail.into());
        self.update_matches(cx);
    }

    /// Replaces the choices, keeping what the user has typed.
    pub fn set_items(&mut self, items: Vec<PickerItem>, cx: &mut Context<Self>) {
        self.items = items;
        self.update_matches(cx);
    }

    /// Sets the text shown when there is nothing to choose from.
    pub fn set_status(&mut self, status: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.status = status.into();
        cx.notify();
    }

    fn update_matches(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text();
        let query = if self.takes_argument {
            text.split_whitespace().next().unwrap_or_default()
        } else {
            text
        };
        let mut scored: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(ix, item)| {
                let names = std::iter::once(item.title.as_ref())
                    .chain(item.aliases.iter().map(String::as_str));
                let best = names.filter_map(|name| fuzzy::score(query, name)).max()?;
                Some((Reverse(best), ix))
            })
            .collect();
        scored.sort_unstable();
        self.matches = scored.into_iter().map(|(_, ix)| ix).collect();
        let typed = text.trim();
        if self.typed.is_some()
            && !typed.is_empty()
            && !self.items.iter().any(|item| item.title == typed)
        {
            self.matches.push(TYPED);
        }
        self.select(0, cx);
    }

    fn select(&mut self, position: usize, cx: &mut Context<Self>) {
        self.selected = position;
        self.scroll.scroll_to_item(position, ScrollStrategy::Top);
        cx.notify();
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.matches.len().max(1);
        self.select((self.selected + 1) % count, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.matches.len().max(1);
        self.select((self.selected + count - 1) % count, cx);
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        self.choose(self.selected, cx);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PickerEvent::Dismissed);
    }

    fn choose(&mut self, position: usize, cx: &mut Context<Self>) {
        let Some(&ix) = self.matches.get(position) else {
            return;
        };
        if ix == TYPED {
            let typed = self.input.read(cx).text().trim().to_string();
            cx.emit(PickerEvent::Typed(typed));
            return;
        }
        let argument = self
            .input
            .read(cx)
            .text()
            .split_whitespace()
            .nth(1)
            .filter(|_| self.takes_argument)
            .map(str::to_string);
        cx.emit(PickerEvent::Confirmed { ix, argument });
    }

    fn render_row(&self, position: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let typed;
        let item = match self.matches[position] {
            TYPED => {
                typed = PickerItem {
                    icon: Some((Icon::Plus, theme::colors().muted)),
                    title: self.input.read(cx).text().trim().to_string().into(),
                    detail: self.typed.clone().unwrap_or_default(),
                    is_name: true,
                    ..Default::default()
                };
                &typed
            }
            ix => &self.items[ix],
        };
        div()
            .id(position)
            .h(theme::scaled(ROW_HEIGHT))
            .w_full()
            .px_2()
            .rounded_md()
            .flex()
            .items_center()
            .gap_3()
            .cursor_pointer()
            .map(|row| {
                if position == self.selected {
                    row.bg(rgb(theme::colors().selected))
                } else {
                    row.hover(|row| row.bg(rgb(theme::colors().hover)))
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| this.choose(position, cx)))
            .children(item.icon.map(|(glyph, color)| icon(glyph, color)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(item.is_name, |names| {
                        names
                            .font_family(theme::mono())
                            .text_size(theme::scaled(theme::mono_size()))
                    })
                    .child(div().min_w_0().truncate().child(item.title.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(theme::colors().muted))
                            .child(item.detail.clone()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(theme::mono())
                    .text_size(theme::scaled(11.))
                    .text_color(rgb(theme::colors().muted))
                    .child(item.keys.clone()),
            )
    }
}

impl Focusable for Picker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.matches.len();
        let rows = uniform_list(
            "picker-rows",
            count,
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.map(|ix| this.render_row(ix, cx)).collect()
            }),
        )
        .track_scroll(&self.scroll)
        .h(theme::scaled(ROW_HEIGHT * count.min(MAX_ROWS) as f32));

        let panel = div()
            .w(theme::scaled(620.))
            .max_w_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::colors().elevated))
            .border_1()
            .border_color(rgb(theme::colors().border))
            .rounded_lg()
            .shadow_lg()
            .overflow_hidden()
            .occlude()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(PickerEvent::Dismissed)))
            .child(
                div()
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(icon(Icon::Search, theme::colors().muted))
                    .child(self.input.clone()),
            )
            .child(div().h(px(1.)).bg(rgb(theme::colors().border)))
            .child(if count == 0 {
                div()
                    .px_3()
                    .py_2()
                    .text_color(rgb(theme::colors().muted))
                    .child(self.status.clone())
                    .into_any_element()
            } else {
                div().p_1().child(rows).into_any_element()
            });

        div()
            .key_context(KEY_CONTEXT)
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(theme::colors().scrim))
            .flex()
            .justify_center()
            .items_start()
            .pt(theme::scaled(90.))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use std::{cell::RefCell, rc::Rc};

    fn item(title: &'static str, alias: &str) -> PickerItem {
        PickerItem {
            title: title.into(),
            aliases: vec![alias.into()],
            ..Default::default()
        }
    }

    #[gpui::test]
    fn filters_and_confirms_with_argument(cx: &mut TestAppContext) {
        cx.update(|cx| {
            text_input::bind_keys(cx);
            bind_keys(cx);
        });
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let items = vec![item("deployments", "deploy"), item("pods", "po")];
            Picker::new("", items, window, cx).with_argument()
        });
        let confirmed = Rc::new(RefCell::new(Vec::new()));
        let log = confirmed.clone();
        cx.update(|_, cx| {
            cx.subscribe(&picker, move |_, event, _| {
                if let PickerEvent::Confirmed { ix, argument } = event {
                    log.borrow_mut().push((*ix, argument.clone()));
                }
            })
            .detach();
        });

        cx.simulate_input("po web");
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("ctrl-u down enter");
        assert_eq!(
            *confirmed.borrow(),
            [(1, Some("web".to_string())), (1, None)]
        );
    }

    #[gpui::test]
    fn chooses_what_was_typed(cx: &mut TestAppContext) {
        cx.update(|cx| {
            text_input::bind_keys(cx);
            bind_keys(cx);
        });
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let items = vec![item("bastion", "jump")];
            let mut picker = Picker::new("", items, window, cx);
            picker.set_typed("Connect through it", cx);
            picker
        });
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let log = chosen.clone();
        cx.update(|_, cx| {
            cx.subscribe(&picker, move |_, event, _| match event {
                PickerEvent::Confirmed { ix, .. } => log.borrow_mut().push(ix.to_string()),
                PickerEvent::Typed(text) => log.borrow_mut().push(text.clone()),
                PickerEvent::Dismissed => {}
            })
            .detach();
        });

        // A match comes first, and what was typed after it.
        cx.simulate_input("bast");
        cx.simulate_keystrokes("enter down enter");
        cx.simulate_keystrokes("ctrl-u");
        cx.simulate_input("me@10.0.0.5");
        cx.simulate_keystrokes("enter");
        // What is already listed is not listed twice.
        cx.simulate_keystrokes("ctrl-u");
        cx.simulate_input("bastion");
        cx.simulate_keystrokes("down enter");
        assert_eq!(*chosen.borrow(), ["0", "bast", "me@10.0.0.5", "0"]);
    }
}
