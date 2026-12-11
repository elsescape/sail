//! Hiding what is indented below a line.

use std::{collections::BTreeSet, ops::RangeInclusive};

use gpui::SharedString;

/// Which lines can be folded, and which are.
#[derive(Default)]
pub struct Folds {
    /// For each line, the last one that folding it hides.
    ends: Vec<Option<usize>>,
    folded: BTreeSet<usize>,
}

impl Folds {
    /// Finds what can be folded, all of which starts out unfolded.
    pub fn new(lines: &[SharedString]) -> Self {
        let mut ends = vec![None; lines.len()];
        // The lines around the current one, with how far each is indented.
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut last = None;
        for (ix, line) in lines.iter().enumerate() {
            let Some(depth) = depth(line) else {
                continue;
            };
            while let Some((start, _)) = open.pop_if(|(_, outer)| *outer >= depth) {
                ends[start] = last.filter(|last| *last > start);
            }
            open.push((ix, depth));
            last = Some(ix);
        }
        for (start, _) in open {
            ends[start] = last.filter(|last| *last > start);
        }
        Self {
            ends,
            folded: BTreeSet::new(),
        }
    }

    /// Whether `line` has anything below it to hide.
    pub fn can_fold(&self, line: usize) -> bool {
        self.end(line).is_some()
    }

    pub fn can_fold_any(&self) -> bool {
        self.ends.iter().any(Option::is_some)
    }

    pub fn is_any_folded(&self) -> bool {
        !self.folded.is_empty()
    }

    /// The lines that are hidden by `line`, if it is folded.
    pub fn hidden(&self, line: usize) -> Option<RangeInclusive<usize>> {
        let end = self.end(line).filter(|_| self.folded.contains(&line))?;
        Some(line + 1..=end)
    }

    pub fn toggle(&mut self, line: usize) {
        if !self.folded.remove(&line) && self.can_fold(line) {
            self.folded.insert(line);
        }
    }

    /// Unfolds everything, or folds everything if nothing is.
    pub fn toggle_all(&mut self) {
        if self.is_any_folded() {
            self.folded.clear();
        } else {
            self.folded = (0..self.ends.len())
                .filter(|&line| self.can_fold(line))
                .collect();
        }
    }

    /// Unfolds what hides `line`.
    pub fn reveal(&mut self, line: usize) {
        let ends = &self.ends;
        self.folded
            .retain(|&start| !(start < line && ends[start].is_some_and(|end| line <= end)));
    }

    /// The lines that are not hidden.
    pub fn visible(&self) -> Vec<usize> {
        let mut visible = Vec::with_capacity(self.ends.len());
        let mut line = 0;
        while line < self.ends.len() {
            visible.push(line);
            line = self.hidden(line).map_or(line, |hidden| *hidden.end()) + 1;
        }
        visible
    }

    fn end(&self, line: usize) -> Option<usize> {
        self.ends.get(line).copied().flatten()
    }
}

/// How deep a line is, unless it is blank and so belongs to the lines around it.
fn depth(line: &str) -> Option<usize> {
    let text = line.trim_start();
    if text.is_empty() {
        return None;
    }
    // YAML lists may be indented no more than the key they belong to.
    let in_list = text == "-" || text.starts_with("- ");
    Some((line.len() - text.len()) * 2 + usize::from(in_list))
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = "\
kind: Pod
spec:
  containers:
  - image: nginx
    name: web

  - image: busybox
  nodeName: n1
status: {}";

    fn folds(text: &str) -> Folds {
        let lines: Vec<_> = text.lines().map(SharedString::from).collect();
        Folds::new(&lines)
    }

    #[test]
    fn finds_blocks_by_indentation() {
        let folds = folds(YAML);
        let blocks: Vec<_> = (0..9).filter(|&line| folds.can_fold(line)).collect();
        assert_eq!(blocks, [1, 2, 3]);
        assert_eq!(folds.ends[1], Some(7));
        // The list is below its key, though no deeper than it.
        assert_eq!(folds.ends[2], Some(6));
        // The blank line is not a part of either item.
        assert_eq!(folds.ends[3], Some(4));
    }

    #[test]
    fn hides_and_reveals_lines() {
        let mut folds = folds(YAML);
        folds.toggle(0);
        assert!(!folds.is_any_folded());
        folds.toggle(2);
        assert_eq!(folds.visible(), [0, 1, 2, 7, 8]);
        assert_eq!(folds.hidden(2), Some(3..=6));
        folds.toggle(2);
        assert_eq!(folds.visible().len(), 9);

        folds.toggle_all();
        assert_eq!(folds.visible(), [0, 1, 8]);
        // Only unfolds what is in the way.
        folds.reveal(6);
        assert_eq!(folds.visible(), [0, 1, 2, 3, 5, 6, 7, 8]);
        folds.toggle_all();
        assert_eq!(folds.visible().len(), 9);
    }

    #[test]
    fn does_not_fold_what_is_flat() {
        assert!(!folds("a\nb\n\n").can_fold_any());
        assert!(!folds("").can_fold_any());
    }
}
