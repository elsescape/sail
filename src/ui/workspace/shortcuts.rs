//! The list of all shortcuts, a page of the settings.

use std::ops::Range;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, ScrollStrategy, SharedString,
    UniformListScrollHandle, Window, div, prelude::*, rgb, uniform_list,
};

use crate::{
    assets::Icon,
    ui::{
        commands::*,
        components::{
            icon,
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

/// The shortcuts, searchable, as a page of the settings.
pub(super) struct Shortcuts {
    input: Entity<TextInput>,
    shortcuts: Vec<Shortcut>,
    /// `None` is all groups.
    group: Option<Group>,
    rows: Vec<Row>,
    scroll: UniformListScrollHandle,
}

impl Shortcuts {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Search actions or keys", cx));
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

    /// The group that is shown; `None` is all of them.
    pub(super) fn group(&self) -> Option<Group> {
        self.group
    }

    pub(super) fn show(&mut self, group: Option<Group>, cx: &mut Context<Self>) {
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
    pub(super) fn cycle_group(&mut self, step: usize, cx: &mut Context<Self>) {
        let position = Group::ALL.iter().position(|it| Some(*it) == self.group);
        // All groups come first.
        let next = (position.map_or(0, |at| at + 1) + step) % (Group::ALL.len() + 1);
        self.show(next.checked_sub(1).map(|at| Group::ALL[at]), cx);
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
                .text_color(rgb(theme::colors().accent))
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
                    .border_color(rgb(theme::colors().border))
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
                            .text_color(rgb(theme::colors().muted))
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
            .border_color(rgb(theme::colors().border))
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
                    .border_color(rgb(theme::colors().accent))
                    .bg(rgb(theme::colors().background))
                    .child(icon(Icon::Search, theme::colors().muted))
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(theme::colors().muted))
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
        .bg(rgb(theme::colors().border))
        .text_color(rgb(theme::colors().text))
        .font_family(theme::mono())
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
                .text_color(rgb(theme::colors().muted))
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
        div()
            .size_full()
            .pt_3()
            .flex()
            .flex_col()
            .child(self.render_search())
            .child(div().flex_1().min_h_0().child(list))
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
