//! How one text differs from another, line by line.

/// Beyond this many pairs of lines to compare, changed lines are shown as all replaced.
const MAX_CELLS: usize = 4_000_000;

/// A line of a text, in comparing it before and after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffLine {
    Same(String),
    Removed(String),
    Added(String),
    /// How many unchanged lines are left out.
    Skipped(usize),
}

/// The lines that changed, with `context` unchanged lines around each.
pub fn lines(before: &str, after: &str, context: usize) -> Vec<DiffLine> {
    hunks(all_lines(before, after), context)
}

/// Every line of both texts, in order, marked as kept, removed or added.
fn all_lines(before: &str, after: &str) -> Vec<DiffLine> {
    let before: Vec<&str> = before.lines().collect();
    let after: Vec<&str> = after.lines().collect();
    let prefix = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old = &before[prefix..before.len() - suffix];
    let new = &after[prefix..after.len() - suffix];
    let same = |line: &&str| DiffLine::Same((*line).into());
    let mut lines: Vec<DiffLine> = before[..prefix].iter().map(same).collect();
    let (n, m) = (old.len(), new.len());
    if (n + 1) * (m + 1) > MAX_CELLS {
        lines.extend(old.iter().map(|line| DiffLine::Removed((*line).into())));
        lines.extend(new.iter().map(|line| DiffLine::Added((*line).into())));
    } else {
        // The longest common subsequence of what follows each pair of positions.
        let mut common = vec![0u32; (n + 1) * (m + 1)];
        let at = |i: usize, j: usize| i * (m + 1) + j;
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                common[at(i, j)] = if old[i] == new[j] {
                    common[at(i + 1, j + 1)] + 1
                } else {
                    common[at(i + 1, j)].max(common[at(i, j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && old[i] == new[j] {
                lines.push(DiffLine::Same(old[i].into()));
                i += 1;
                j += 1;
            } else if j == m || (i < n && common[at(i + 1, j)] >= common[at(i, j + 1)]) {
                lines.push(DiffLine::Removed(old[i].into()));
                i += 1;
            } else {
                lines.push(DiffLine::Added(new[j].into()));
                j += 1;
            }
        }
    }
    lines.extend(before[before.len() - suffix..].iter().map(same));
    lines
}

/// Leaves out unchanged lines further than `context` from any change.
fn hunks(lines: Vec<DiffLine>, context: usize) -> Vec<DiffLine> {
    let changed: Vec<usize> = (0..lines.len())
        .filter(|&ix| !matches!(lines[ix], DiffLine::Same(_)))
        .collect();
    let is_near = |ix: usize| {
        let next = changed.partition_point(|&changed| changed < ix);
        let after = changed.get(next).is_some_and(|&c| c - ix <= context);
        let before = next > 0 && ix - changed[next - 1] <= context;
        after || before
    };
    let mut kept = Vec::new();
    let mut skipped = 0;
    for (ix, line) in lines.into_iter().enumerate() {
        if matches!(line, DiffLine::Same(_)) && !is_near(ix) {
            skipped += 1;
            continue;
        }
        if skipped > 0 {
            kept.push(DiffLine::Skipped(skipped));
            skipped = 0;
        }
        kept.push(line);
    }
    if skipped > 0 {
        kept.push(DiffLine::Skipped(skipped));
    }
    kept
}
