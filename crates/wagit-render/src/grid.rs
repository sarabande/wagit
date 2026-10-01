//! Pure text layout for the transient grid - no ratatui types, so column
//! math is testable without a terminal. `view.rs` turns the returned rows
//! into styled `Line`s afterward, the same split `diff_line_spans`/`row_line`
//! already use between "what text goes where" and "what color it is".

use unicode_width::UnicodeWidthStr;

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
        // A bare `cells.chunks(per_column)` cannot produce that - `chunks`
        // always yields full-size chunks followed by one smaller
        // remainder, so 37 at `per_column = 13` is mechanically 13/13/11.
        // Evening it out means handing the remainder to the *first*
        // columns one row at a time instead: with `columns_needed = 3` and
        // `remainder = 37 % 3 = 1`, exactly the first column gets the one
        // extra row.
        let columns_needed = cells.len().div_ceil(budget).max(1);
        let base = cells.len() / columns_needed;
        let remainder = cells.len() % columns_needed;
        let mut start = 0;
        for chunk_index in 0..columns_needed {
            let this_size = base + usize::from(chunk_index < remainder);
            let chunk = &cells[start..start + this_size];
            start += this_size;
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
    // Display columns, not `str::len()`'s UTF-8 bytes - a group's heading
    // can be built from a live remote or branch name and hold CJK or
    // emoji, and bytes overcounts those worse than even a char count
    // would, which then compounds with the char-counted `format!` padding
    // below into a column far wider on screen than its content needs.
    let column_widths: Vec<usize> = column_texts
        .iter()
        .map(|col| col.iter().map(|(text, _)| text.width()).max().unwrap_or(0) + 2)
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
                let padded = pad_display_width(&text, column_widths[col]);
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

/// Pads `s` with spaces until it fills `width` *display* columns - the
/// `format!("{:<width$}", s)` this replaces pads on Rust's own `width`
/// count, which is characters, not columns, and so under-pads a string
/// holding anything wider than one column per character. This module is
/// where it lives rather than `view`/`modal_view`, which both call it too:
/// it is a dependency-free leaf and they aren't, so the alternative would
/// have been a cycle.
pub(crate) fn pad_display_width(s: &str, width: usize) -> String {
    let mut out = s.to_string();
    out.push_str(&" ".repeat(width.saturating_sub(s.width())));
    out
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

    /// A single group taller than its height budget splits across several
    /// columns under one heading - the dispatch popup's own shape (one
    /// "Transient and dwim commands" group, 37-odd rows, three columns
    /// rather than one 37-row column swallowing the buffer above it). This
    /// function's own doc comment states the exact claim: "37 rows in a
    /// budget of 13 becomes 13/12/12, not 13/13/11" - i.e. genuinely
    /// evened out, not front-loaded. The code that comment sits on is a
    /// bare `cells.chunks(per_column)`, which cannot produce 13/12/12 at
    /// all: `chunks` always yields full-size chunks followed by one
    /// smaller remainder chunk, so 37 elements at `per_column = 13`
    /// (`37.div_ceil(3)`) is mechanically 13/13/11 - confirmed by hand
    /// before writing this test, not assumed from reading the comment
    /// alone.
    #[test]
    fn a_tall_group_is_genuinely_evened_out_across_its_columns() {
        let cells: Vec<(&str, &str, bool)> = (0..37).map(|_| ("k", "row", true)).collect();
        let groups = vec![("Dispatch", cells)];

        let rows = layout_groups(&groups, 200, 14); // budget = 14 - 1 = 13

        // rows[0] is the header row (blank in every column but the first -
        // "Dispatch" itself is real text there, which is why counting has
        // to skip this row entirely rather than filtering by kind or
        // emptiness); every row after it is real data, or the empty pad a
        // shorter column gets past its own last real row.
        let columns = rows[0].len();
        let mut sizes = vec![0usize; columns];
        for row in &rows[1..] {
            for (col, cell) in row.iter().enumerate() {
                // Padded (not just empty) - a shorter column's pad cell is
                // `column_widths[col]` spaces, not `""`.
                if !cell.0.trim().is_empty() {
                    sizes[col] += 1;
                }
            }
        }
        assert_eq!(
            sizes,
            vec![13, 12, 12],
            "37 rows over a budget of 13 should even out to 13/12/12, not \
             front-load into 13/13/11 - the exact claim this function's own \
             doc comment makes"
        );
    }

    #[test]
    fn a_disabled_row_keeps_its_disabled_kind_when_laid_out_side_by_side() {
        let groups = vec![("Use", vec![("a", "Apply", true), ("l", "List", false)])];
        let rows = layout_groups(&groups, 80, 20);
        assert_eq!(rows[2][0].1, CellKind::Disabled);
    }

    /// The log popup's own switch grid, at the scale that actually ships:
    /// eighteen switches over four groups (`wagit-app/src/log_actions.rs`'s
    /// `SWITCHES` - "Commit limiting" (6), "History simplification" (3),
    /// "Commit ordering" (2), "Formatting" (7)), laid out at realistic
    /// widths rather than the handful of two-and-three-cell fixtures the
    /// rest of this file's tests use. Checks two things a small fixture
    /// can't: that a grid this size still lands multiple groups *side by
    /// side* rather than falling back to one column per band, at both a
    /// merely-wide terminal (120 columns - the four groups' own widest
    /// cells sum to 193, so only two fit together there, which is the
    /// fallback logic working as intended, not a bug) and one wide enough
    /// for all four (200); and that every one of the eighteen rows
    /// survives with its own text and `CellKind` intact - not just present
    /// somewhere in a flattened string, which would pass even if two
    /// cells' text ran together with no separating space between them.
    #[test]
    fn the_log_popups_full_switch_grid_scales_from_two_columns_to_four() {
        let groups: Vec<BorrowedGroup<'_>> = vec![
            (
                "Commit limiting",
                vec![
                    ("-n", "Limit number of commits (-n256)", true),
                    ("-A", "Limit to author (--author)", true),
                    ("-F", "Search messages (--grep)", true),
                    ("-G", "Search changes (-G)", true),
                    ("-S", "Search occurrences (-S)", true),
                    ("-L", "Trace line evolution (-L)", true),
                ],
            ),
            (
                "History simplification",
                vec![
                    (
                        "-D",
                        "Simplify by decoration (--simplify-by-decoration)",
                        true,
                    ),
                    ("--", "Limit to files (--)", true),
                    (
                        "-f",
                        "Follow renames when showing single-file log (--follow)",
                        true,
                    ),
                ],
            ),
            (
                "Commit ordering",
                vec![
                    (
                        "-o",
                        "Order commits by (--[topo|author-date|date]-order)",
                        true,
                    ),
                    ("-r", "Reverse order (--reverse)", true),
                ],
            ),
            (
                "Formatting",
                vec![
                    ("-g", "Show graph (--graph)", true),
                    ("-c", "Show graph in color (--color)", true),
                    ("-d", "Show refnames (--decorate)", true),
                    // Three of the popup's real switches are dim in
                    // practice (`=S`/`-h`/`-p` are all live now, but `-s`
                    // still isn't) - mixing an
                    // unsupported row in is what makes this fixture check
                    // `CellKind::Disabled` too, not just `Enabled`.
                    ("-s", "Show diffstats (--stat)", false),
                    ("=S", "Show signatures (--show-signature)", true),
                    ("-h", "Show header (++header)", true),
                    ("-p", "Show diffs (--patch)", true),
                ],
            ),
        ];
        let total_rows: usize = groups.iter().map(|(_, rows)| rows.len()).sum();
        assert_eq!(total_rows, 18, "fixture sanity: the real popup's count");

        let narrow = layout_groups(&groups, 120, 20);
        assert!(
            narrow.iter().any(|row| row.len() >= 2),
            "at 120 columns, at least two of the four groups should share a \
             band rather than every one getting its own - got at most {} \
             column(s) per row",
            narrow.iter().map(|r| r.len()).max().unwrap_or(0)
        );

        let wide = layout_groups(&groups, 200, 20);
        assert_eq!(
            wide.iter().map(|r| r.len()).max().unwrap_or(0),
            4,
            "at 200 columns - wider than all four groups' own widest cells \
             summed - every group should share one band"
        );

        let rows = narrow;
        for (group_name, expected) in &groups {
            assert!(
                rows.iter()
                    .flatten()
                    .any(|(text, kind)| text.trim_end() == *group_name
                        && *kind == CellKind::Header),
                "heading {group_name:?} missing from the laid-out grid"
            );
            for (key, label, enabled) in expected {
                let want_text = format!("{key}  {label}");
                let want_kind = if *enabled {
                    CellKind::Enabled
                } else {
                    CellKind::Disabled
                };
                assert!(
                    rows.iter()
                        .flatten()
                        .any(|(text, kind)| text.trim_end() == want_text && *kind == want_kind),
                    "row {want_text:?} (group {group_name:?}) missing, or not \
                     {want_kind:?}, in the laid-out grid"
                );
            }
        }
    }

    /// A group's heading can be built from a live remote or branch name
    /// (`"Configure {remote}"` and friends), which can hold CJK or emoji. `column_widths` measured
    /// a cell with `str::len()` - UTF-8 *bytes*, not even characters - and
    /// the padding then applied that byte count as a *character* budget to
    /// `format!`'s own char-counted `width$`. Both errors compound in the
    /// same direction, so a wide-heading column ends up far wider on
    /// screen than its content needs, pushing every column after it out of
    /// place. This checks the second column starts at the column its own
    /// content plus two spaces of padding would put it at - not wherever a
    /// byte-inflated first column happens to push it.
    #[test]
    fn a_wide_character_heading_does_not_push_the_next_column_out_of_place() {
        let groups = vec![
            ("中文配置项目名称", vec![("a", "x", true)]),
            ("Use", vec![("b", "y", true)]),
        ];
        let rows = layout_groups(&groups, 80, 20);

        // The first column's content is "a  x" (4 columns) - its own
        // heading is wider (16 display columns for 8 CJK characters), so
        // the heading, not the row, sets the column's width: 16 + 2 = 18.
        let second_column_starts_at = |text: &str| text.width();
        assert_eq!(
            second_column_starts_at(&rows[0][0].0),
            18,
            "first column's rendered width: {:?}",
            rows[0][0].0
        );
    }
}
