//! Pure text layout for the transient grid - no ratatui types, so column
//! math is testable without a terminal. `view.rs` turns the returned rows
//! into styled `Line`s afterward, the same split `diff_line_spans`/`row_line`
//! already use between "what text goes where" and "what color it is".

/// What a grid cell is, for styling: a bold group-title row, a normal
/// enabled `key  help` row, or one real Magit has that the app can't run
/// yet (dimmed, from `TransientAction`/`Switch::enabled` being false).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    Header,
    Enabled,
    Disabled,
}

/// One row of the grid: `(text, kind)` - the caller styles each cell by
/// `kind` (bold/colored title, plain, or dimmed).
pub type GridRow = Vec<(String, CellKind)>;

/// The borrowed twin of `wagit_view::ActionGroup`: the same shape, with
/// the heading and labels borrowed rather than owned. The renderer never
/// needs to own them - it lays out text it was handed and drops it at the
/// end of the frame.
pub(crate) type BorrowedRow<'a> = (&'a str, &'a str, bool);
pub(crate) type BorrowedGroup<'a> = (&'a str, Vec<BorrowedRow<'a>>);

/// Lays `groups` out side by side, one column per group, each column's
/// width set to its own widest cell (title or `key  help` row) plus 2
/// spaces of padding. Falls back to stacking groups vertically (title row,
/// then its rows, no column padding) when the side-by-side width would
/// exceed `max_width`.
/// `max_height` is how many rows the grid may occupy. A group taller than
/// that is split across several columns under a single heading, which is
/// what Magit does for its dispatch popup - one "Transient and dwim
/// commands" heading over three columns, rather than one 37-row column
/// that swallows the buffer above it.
pub fn layout_groups(
    groups: &[BorrowedGroup<'_>],
    max_width: usize,
    max_height: usize,
) -> Vec<GridRow> {
    let formatted: Vec<(&str, Vec<(String, CellKind)>)> = groups
        .iter()
        .map(|(title, rows)| {
            let cells = rows
                .iter()
                .map(|(key, help, enabled)| {
                    let kind = if *enabled {
                        CellKind::Enabled
                    } else {
                        CellKind::Disabled
                    };
                    (format!("{key}  {help}"), kind)
                })
                .collect();
            (*title, cells)
        })
        .collect();
    layout_columns(&formatted, max_width, max_height)
}

/// The column packer itself, over cells that are already text. Switch rows
/// (`[x] -a  label`) go through here too, which is what keeps a popup with
/// eighteen of them - the log popup - from being eighteen lines tall.
pub fn layout_columns(
    groups: &[(&str, Vec<(String, CellKind)>)],
    max_width: usize,
    max_height: usize,
) -> Vec<GridRow> {
    if groups.is_empty() {
        return Vec::new();
    }

    // One row of the budget is the heading itself.
    let budget = max_height.saturating_sub(1).max(1);
    let mut column_texts: Vec<Vec<(String, CellKind)>> = Vec::new();
    for (title, cells) in groups {
        // Split into as few columns as the budget allows, then even them
        // out: 37 rows in a budget of 13 becomes 13/12/12, not 13/13/11.
        let columns_needed = cells.len().div_ceil(budget).max(1);
        let per_column = cells.len().div_ceil(columns_needed).max(1);
        for (chunk_index, chunk) in cells.chunks(per_column).enumerate() {
            // The heading names the whole group, so only the first of its
            // columns carries it; the rest align under a blank.
            let heading = if chunk_index == 0 {
                title.to_string()
            } else {
                String::new()
            };
            let mut lines = vec![(heading, CellKind::Header)];
            lines.extend(chunk.iter().cloned());
            column_texts.push(lines);
        }
    }
    let column_widths: Vec<usize> = column_texts
        .iter()
        .map(|col| col.iter().map(|(text, _)| text.len()).max().unwrap_or(0) + 2)
        .collect();

    // A heading row where every column is blank (the popup title already
    // named the only group) is a wasted line.
    let skip_headings = column_texts
        .iter()
        .all(|c| c.first().is_some_and(|(text, _)| text.is_empty()));
    if skip_headings {
        for col in column_texts.iter_mut() {
            col.remove(0);
        }
    }

    // Flow the columns into bands that fit the width, rather than giving up
    // and stacking everything in one column the moment the full set is too
    // wide - which made a wide popup *taller* than no columns at all.
    let mut rows: Vec<GridRow> = Vec::new();
    let mut band: Vec<usize> = Vec::new();
    let mut band_width = 0usize;
    for index in 0..column_texts.len() {
        let width = column_widths[index];
        // Always place at least one column per band, even if it alone is
        // wider than the budget - otherwise a single long label loops.
        if !band.is_empty() && band_width + width > max_width {
            emit_band(
                &mut rows,
                &column_texts,
                &column_widths,
                &band,
                skip_headings,
            );
            band.clear();
            band_width = 0;
        }
        band.push(index);
        band_width += width;
    }
    emit_band(
        &mut rows,
        &column_texts,
        &column_widths,
        &band,
        skip_headings,
    );
    rows
}

fn emit_band(
    rows: &mut Vec<GridRow>,
    column_texts: &[Vec<(String, CellKind)>],
    column_widths: &[usize],
    band: &[usize],
    skip_headings: bool,
) {
    if band.is_empty() {
        return;
    }
    let height = band
        .iter()
        .map(|&i| column_texts[i].len())
        .max()
        .unwrap_or(0);
    for row_index in 0..height {
        let cells = band
            .iter()
            .map(|&col| {
                let (text, kind) = column_texts[col]
                    .get(row_index)
                    .cloned()
                    .unwrap_or((String::new(), CellKind::Enabled));
                let padded = format!("{text:<width$}", width = column_widths[col]);
                let kind = if row_index == 0 && !skip_headings {
                    CellKind::Header
                } else {
                    kind
                };
                (padded, kind)
            })
            .collect();
        rows.push(cells);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_groups_lay_out_side_by_side() {
        let groups = vec![
            ("Create", vec![("c", "Commit", true)]),
            (
                "Edit HEAD",
                vec![("e", "Extend", true), ("a", "Amend", true)],
            ),
        ];
        let rows = layout_groups(&groups, 80, 20);

        assert_eq!(rows.len(), 3); // header + 2 (tallest column)
        assert_eq!(rows[0].len(), 2); // 2 columns per row
        assert_eq!(rows[0][0].1, CellKind::Header);
        assert!(rows[0][0].0.trim() == "Create");
        assert!(rows[1][0].0.trim() == "c  Commit");
        assert!(rows[2][0].0.trim().is_empty()); // Create column has no 2nd row
        assert!(rows[2][1].0.trim() == "a  Amend");
    }

    #[test]
    /// Columns that don't fit side by side flow into bands stacked below
    /// each other, rather than collapsing into one column - a wide popup
    /// used to come out *taller* than if it had never been columned.
    fn groups_too_wide_to_sit_together_flow_into_bands() {
        let groups = vec![
            ("Create", vec![("c", "Commit", true)]),
            ("Edit HEAD", vec![("e", "Extend", true)]),
        ];
        let rows = layout_groups(&groups, 5, 20);

        assert!(
            rows.iter().all(|r| r.len() == 1),
            "one column per band at this width"
        );
        assert_eq!(rows.len(), 4); // "Create", "c  Commit", "Edit HEAD", "e  Extend"
        assert_eq!(rows[0][0].0.trim(), "Create");
        assert_eq!(rows[0][0].1, CellKind::Header);
        assert_eq!(rows[2][0].0.trim(), "Edit HEAD");
    }

    #[test]
    /// Two narrow groups that do fit share a band, so the grid is as short
    /// as the taller of them.
    fn groups_that_fit_share_a_band() {
        let groups = vec![("A", vec![("a", "x", true)]), ("B", vec![("b", "y", true)])];
        let rows = layout_groups(&groups, 80, 20);

        assert_eq!(rows.len(), 2, "heading row plus one row of entries");
        assert_eq!(rows[0].len(), 2, "both groups on the same band");
    }

    #[test]
    fn empty_groups_produce_no_rows() {
        assert!(layout_groups(&[], 80, 20).is_empty());
    }

    #[test]
    fn a_disabled_row_keeps_its_disabled_kind_when_laid_out_side_by_side() {
        let groups = vec![("Use", vec![("a", "Apply", true), ("l", "List", false)])];
        let rows = layout_groups(&groups, 80, 20);
        assert_eq!(rows[2][0].1, CellKind::Disabled);
    }
}
