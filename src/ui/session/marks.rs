//! Marking rows, to change several objects at once.

use std::collections::HashSet;

use gpui::Context;

use super::{Session, rows::RowKey};
use crate::k8s::ObjectRef;

impl Session {
    pub(super) fn is_marked(&self, position: usize) -> bool {
        self.key_at(position)
            .is_some_and(|key| self.marked.contains(&key))
    }

    /// How many of the rows on screen are marked.
    pub(super) fn count_marked(&self) -> usize {
        if self.marked.is_empty() {
            return 0;
        }
        (0..self.visible.len())
            .filter(|&position| self.is_marked(position))
            .count()
    }

    fn key_at(&self, position: usize) -> Option<RowKey> {
        let row = self.table.rows.get(*self.visible.get(position)?)?;
        Some(RowKey::of(row))
    }

    pub(super) fn toggle_mark(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.key_at(self.selected) else {
            return;
        };
        // Nothing can be done to several containers.
        if self.view.resource.is_containers() {
            return;
        }
        self.last_marked = None;
        if !self.marked.remove(&key) {
            self.marked.insert(key.clone());
            self.last_marked = Some(key);
        }
        cx.notify();
    }

    /// Marks all rows between the one that was marked last and the selected one.
    pub(super) fn mark_range(&mut self, cx: &mut Context<Self>) {
        let last = self
            .last_marked
            .as_ref()
            .filter(|key| self.marked.contains(key));
        let last = last.and_then(|last| {
            (0..self.visible.len()).find(|&ix| self.key_at(ix).as_ref() == Some(last))
        });
        let Some(last) = last else {
            self.toggle_mark(cx);
            return;
        };
        let range = last.min(self.selected)..=last.max(self.selected);
        let keys: Vec<_> = range.filter_map(|position| self.key_at(position)).collect();
        self.last_marked = keys.last().cloned();
        self.marked.extend(keys);
        cx.notify();
    }

    pub(super) fn clear_marks(&mut self, cx: &mut Context<Self>) {
        self.marked.clear();
        cx.notify();
    }

    /// Forgets marks of what is gone.
    pub(super) fn prune_marks(&mut self) {
        if !self.marked.is_empty() {
            let rows: HashSet<_> = self.table.rows.iter().map(RowKey::of).collect();
            self.marked.retain(|key| rows.contains(key));
        }
    }

    /// What a change applies to: the marked rows that are on screen, or else the selected one.
    pub(super) fn targets(&self) -> Vec<ObjectRef> {
        let marked: Vec<_> = (0..self.visible.len())
            .filter(|&position| self.is_marked(position))
            .filter_map(|position| self.object_at(position))
            .collect();
        if marked.is_empty() {
            self.selected_object().into_iter().collect()
        } else {
            marked
        }
    }
}
