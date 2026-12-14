use crate::{k8s::Table, ui::theme};

const CELL_PADDING: f32 = 20.0;
const MAX_COLUMN_CHARS: usize = 70;
/// Room in the header for the sort arrow.
const SORT_ARROW_CHARS: usize = 2;

/// How wide each column has to be to fit its cells.
pub fn column_widths(table: &Table) -> Vec<f32> {
    table
        .columns
        .iter()
        .enumerate()
        .map(|(ix, column)| {
            let widest = table
                .rows
                .iter()
                .filter_map(|row| row.cells.get(ix))
                .map(|cell| cell.chars().count())
                .max()
                .unwrap_or_default();
            let chars = widest
                .max(column.name.chars().count() + SORT_ARROW_CHARS)
                .min(MAX_COLUMN_CHARS);
            chars as f32 * theme::mono_advance() + CELL_PADDING
        })
        .collect()
}
