//! The list of all shortcuts.

use std::ops::Range;

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, MouseButton, ScrollStrategy,
    SharedString, UniformListScrollHandle, Window, div, prelude::*, rgb, rgba, uniform_list,
};

use super::{Workspace, popups::Popup};
use crate::{
    assets::Icon,
    ui::{
        commands::*,
        components::{
            icon, nav_row,
            text_input::{self, TextInput},
        },
        theme,
    },
};

const ROW_HEIGHT: f32 = 36.0;

/// Something to do, and the keys for it.
struct Shortcut {
    group: Group,
    label: SharedString,
    /// The keys to press, for each of the ways to do it.
    keys: Vec<Vec<String>>,
    /// What to search in, in lower case.
    search: String,
}

impl Shortcut {
    fn new(group: Group, label: impl Into<SharedString>, keys: &[&str]) -> Self {
        let label = label.into();
        let mut search = label.to_lowercase();
        for keys in keys {
            // People type either of `cmd-p`, `cmd p` and `⌘P`.
            search += &format!("\n{keys}\n{}", display_keys(keys).to_lowercase());
        }
        Self {
            group,
            label,
            keys: keys.iter().map(|keys| key_caps(keys)).collect(),
            search,
        }
    }

    fn matches(&self, query: &str) -> bool {
        query
            .to_lowercase()
            .replace('+', "-")
            .split_whitespace()
            .all(|word| self.search.contains(word))
    }
}

/// All shortcuts, by group.
fn shortcuts() -> Vec<Shortcut> {
    let mut all: Vec<Shortcut> = Vec::new();
    let commands = commands();
    // The same may have different keys in different places.
    for same in commands.chunk_by(|a, b| a.label == b.label) {
        let keys: Vec<_> = same.iter().flat_map(|it| it.keys.clone()).collect();
        if !keys.is_empty() {
            let label = same[0].label.trim_end_matches('…').to_string();
            all.push(Shortcut::new(same[0].group, label, &keys));
        }
    }
    // Those with a number, and those of what is not a command.
    all.extend([
        Shortcut::new(Group::Window, "Switch to tab", &["cmd-1…9"]),
        Shortcut::new(Group::Clusters, "Switch to recent namespace", &["1…9"]),
        Shortcut::new(Group::Text, "Stop editing", &["escape"]),
        Shortcut::new(
            Group::Text,
            "Previous match, while searching",
            &["shift-enter"],
        ),
    ]);
    all.sort_by_key(|it| Group::ALL.iter().position(|group| *group == it.group));
    all
}

#[derive(Clone, Copy)]
enum Row {
    Heading(Group),
    /// The shortcut at this position.
    Shortcut(usize),
}

pub(super) struct Dismissed;

pub(super) struct Shortcuts {
    input: Entity<TextInput>,
    shortcuts: Vec<Shortcut>,
    /// `None` is all groups.
    group: Option<Group>,
    rows: Vec<Row>,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<Dismissed> for Shortcuts {}

impl Shortcuts {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Search actions or keys", cx));
        window.focus(&input.focus_handle(cx), cx);
        cx.subscribe(&input, |this, _, _: &text_input::Changed, cx| {
            // What is searched for may be in any group.
            this.show(None, cx);
        })
        .detach();
        let mut this = Self {
            input,
            shortcuts: shortcuts(),
            group: None,
            rows: Vec::new(),
            scroll: UniformListScrollHandle::new(),
        };
        this.show(None, cx);
        this
    }

    fn show(&mut self, group: Option<Group>, cx: &mut Context<Self>) {
        self.group = group;
        let query = self.input.read(cx).text();
        self.rows.clear();
        let mut heading = None;
        for (ix, shortcut) in self.shortcuts.iter().enumerate() {
            let shown = group.is_none_or(|group| group == shortcut.group);
            if !shown || !shortcut.matches(query) {
                continue;
            }
            if heading != Some(shortcut.group) {
                heading = Some(shortcut.group);
                self.rows.push(Row::Heading(shortcut.group));
            }
            self.rows.push(Row::Shortcut(ix));
        }
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Shows the group that is `step` after this one.
    fn cycle_group(&mut self, step: usize, cx: &mut Context<Self>) {
        let position = Group::ALL.iter().position(|it| Some(*it) == self.group);
        // All groups come first.
        let next = (position.map_or(0, |at| at + 1) + step) % (Group::ALL.len() + 1);
        self.show(next.checked_sub(1).map(|at| Group::ALL[at]), cx);
    }

    fn render_groups(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let groups = std::iter::once(None).chain(Group::ALL.map(Some));
        let rows = groups.enumerate().map(|(ix, group)| {
            let selected = group == self.group;
            nav_row(ix, selected)
                .when(!selected, |row| row.text_color(rgb(theme::MUTED)))
                .on_click(cx.listener(move |this, _, _, cx| this.show(group, cx)))
                .child(group.map_or("All shortcuts", Group::label))
        });
        div()
            .id("groups")
            .flex_none()
            .w(theme::scaled(190.))
            .py_2()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            .children(rows)
    }

    fn render_row(&self, ix: usize) -> impl IntoElement + use<> {
        let row = div()
            .w_full()
            .h(theme::scaled(ROW_HEIGHT))
            .px(theme::scaled(theme::GUTTER))
            .flex()
            .items_center();
        match self.rows[ix] {
            Row::Heading(group) => row
                .text_size(theme::scaled(11.))
                .text_color(rgb(theme::ACCENT))
                .child(group.label()),
            Row::Shortcut(ix) => {
                let shortcut = &self.shortcuts[ix];
                let keys = shortcut.keys.iter().enumerate().map(|(ix, caps)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .when(ix > 0, |keys| keys.child(div().px_1().child("or")))
                        .children(caps.iter().map(|cap| key_cap(cap.clone())))
                });
                row.gap_3()
                    .border_t_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(shortcut.label.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .text_size(theme::scaled(11.))
                            .text_color(rgb(theme::MUTED))
                            .children(keys),
                    )
            }
        }
    }

    fn render_search(&self) -> impl IntoElement + use<> {
        let rows = self.rows.iter();
        let count = rows.filter(|row| matches!(row, Row::Shortcut(_))).count();
        div()
            .flex_none()
            .px(theme::scaled(theme::GUTTER))
            .pb_3()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(theme::scaled(30.))
                    .overflow_hidden()
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(theme::ACCENT))
                    .bg(rgb(theme::BACKGROUND))
                    .child(icon(Icon::Search, theme::MUTED))
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(theme::MUTED))
                    .child(format!(
                        "{count} {}",
                        if count == 1 { "shortcut" } else { "shortcuts" }
                    )),
            )
    }
}

pub(super) fn key_cap(label: String) -> impl IntoElement {
    div()
        .h(theme::scaled(20.))
        .min_w(theme::scaled(20.))
        .px(theme::scaled(5.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .bg(rgb(theme::BORDER))
        .text_color(rgb(theme::TEXT))
        .font_family(theme::MONO)
        .child(label)
}

impl Focusable for Shortcuts {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Shortcuts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = if self.rows.is_empty() {
            div()
                .p(theme::scaled(theme::GUTTER))
                .text_color(rgb(theme::MUTED))
                .child("No matches")
                .into_any_element()
        } else {
            uniform_list(
                "shortcuts",
                self.rows.len(),
                cx.processor(|this, range: Range<usize>, _, _| {
                    range.map(|ix| this.render_row(ix)).collect()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .into_any_element()
        };
        let panel = div()
            .w(theme::scaled(820.))
            .max_w_full()
            .h(theme::scaled(580.))
            .max_h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::ELEVATED))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .rounded_lg()
            .shadow_lg()
            .overflow_hidden()
            .occlude()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(Dismissed)))
            .child(
                div()
                    .flex_none()
                    .h(theme::scaled(42.))
                    .px(theme::scaled(theme::GUTTER))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(theme::scaled(15.))
                    .child(icon(Icon::Keyboard, theme::ACCENT))
                    .child("Keyboard shortcuts"),
            )
            .child(self.render_search())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.render_groups(cx))
                    .child(div().flex_1().min_w_0().h_full().child(list)),
            )
            .child(
                div()
                    .flex_none()
                    .p_2()
                    .flex()
                    .justify_end()
                    .border_t_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .id("close")
                            .h(theme::scaled(28.))
                            .pl_3()
                            .pr_1()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .cursor_pointer()
                            .hover(|button| button.bg(rgb(theme::HOVER)))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Dismissed)))
                            .child("Close")
                            .child(
                                div()
                                    .text_size(theme::scaled(11.))
                                    .child(key_cap("esc".into())),
                            ),
                    ),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x0000_0066))
            .p(theme::scaled(16.))
            .flex()
            .items_center()
            .justify_center()
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.cycle_group(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                this.cycle_group(Group::ALL.len(), cx);
            }))
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(Dismissed)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(panel)
    }
}

impl Workspace {
    pub(super) fn show_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let view = cx.new(|cx| Shortcuts::new(window, cx));
        let subscription = cx.subscribe_in(&view, window, |this, _, _: &Dismissed, window, cx| {
            this.popup = None;
            this.focus_content(window, cx);
            cx.notify();
        });
        self.popup = Some(Popup {
            view: view.into(),
            choices: Vec::new(),
            _loading: None,
            _subscription: subscription,
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(query: &str) -> Vec<String> {
        let all = shortcuts();
        let found = all.iter().filter(|it| it.matches(query));
        found.map(|it| it.label.to_string()).collect()
    }

    #[test]
    fn finds_shortcuts_by_name_and_keys() {
        assert!(found("").len() > 80);
        assert_eq!(found("shell")[0], "Open shell");
        for query in ["cmd-shift-n", "cmd+shift+n", "CMD SHIFT-N", "⌘⇧N"] {
            assert!(
                found(query).contains(&"Move tab to new window".to_string()),
                "{query}"
            );
        }
        assert!(found("no such thing").is_empty());
    }

    #[test]
    fn groups_are_together_and_have_shortcuts() {
        let mut groups: Vec<_> = shortcuts().iter().map(|it| it.group).collect();
        groups.dedup();
        assert_eq!(groups, Group::ALL);
    }
}
