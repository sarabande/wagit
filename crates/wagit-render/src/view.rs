//! Pure rendering: turns `Row`/`Theme`/`Modal` grouped-view data into
//! styled ratatui `Line`/`ListItem`s. Nothing here owns state or talks to
//! `GitService` - `render.rs` calls into this module and decides *when* to
//! redraw, not *how* a given row/theme pair looks.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::row::Row;
use crate::theme::Theme;
use wagit_view::ModalView;
use wagit_view::node::{LineKind, RefFocus, RefKind};

pub(crate) fn header_line(
    label: &str,
    ref_name: &str,
    ref_style: Color,
    summary: &str,
) -> Line<'static> {
    Line::from(vec![
        Span::raw(format!("{label:<10}")),
        Span::styled(ref_name.to_string(), Style::default().fg(ref_style)),
        Span::raw(format!(" {summary}")),
    ])
}

/// `Head:`/`Merge:`/`Push:`/`Tag:` lines, present only when that ref
/// exists - matches `status_screen.py`'s `_header_items` exactly,
/// including the label left-padded to width 10.
pub(crate) fn header_lines(
    branch: &wagit_domain::types::Branch,
    theme: &Theme,
) -> Vec<Line<'static>> {
    // Magit's own line for a repository with no commits, and it replaces
    // the header block rather than joining it: `magit-insert-status-headers`
    // is `(if (magit-rev-verify "HEAD") (magit-insert-headers …) (insert
    // "In the beginning there was darkness"))`, so there is no `Head:`
    // line to go without a summary, and no `Merge:`/`Push:`/`Tag:` either
    // - each of which can be configured before the first commit exists.
    // Dumped from a real Doom Magit against three commit-less
    // repositories, not recalled.
    // It carries **no face at all** - checked against a real magit's text
    // properties, not assumed: the line comes back `font-lock-face=nil`
    // end to end, where the same probe reports `magit-branch-local` for
    // the branch name on a `Head:` line. `magit-insert-status-headers`
    // inserts it with a bare `insert` and no `propertize`. A first cut
    // gave it `theme.head_branch`, which painted an English sentence as
    // though it were a ref - the same mistake made once before for the
    // revision buffer's labels, which carry no face either.
    if branch.unborn {
        return vec![Line::from("In the beginning there was darkness")];
    }

    let mut lines = Vec::new();
    if let Some(summary) = &branch.head_summary {
        lines.push(header_line(
            "Head:",
            &branch.name,
            theme.head_branch,
            summary,
        ));
    }
    if let (Some(upstream), Some(summary)) = (&branch.upstream, &branch.upstream_summary) {
        let label = if branch.upstream_rebase {
            "Rebase:"
        } else {
            "Merge:"
        };
        lines.push(header_line(label, upstream, theme.upstream, summary));
    }
    if let (Some(push_remote), Some(summary)) = (&branch.push_remote, &branch.push_summary) {
        lines.push(header_line("Push:", push_remote, theme.upstream, summary));
    }
    if let Some(tag) = &branch.tag {
        lines.push(Line::from(vec![
            Span::raw(format!("{:<10}", "Tag:")),
            Span::styled(tag.clone(), Style::default().fg(theme.tag)),
        ]));
    }
    lines
}

/// The log buffer's heading, e.g. `Commits in main`, in the section-header
/// face - the buffer's whole header, where the status buffer has four ref
/// lines.
/// The revision buffer's first line: the refs pointing at the commit, then
/// its full hash - magit's own heading for that buffer. The refs are the
/// only faced thing on it (magit-branch-current and friends); the hash
/// carries no face there, unlike in a log row.
/// The cherry buffer's two lines. `Head:` is the status buffer's own, and
/// the second is labelled `Upstream:` - magit passes that keyword to
/// `magit-insert-upstream-branch-header` in place of the `Merge:`/`Rebase:`
/// it would otherwise pick.
/// Reserves the margin's columns at the right edge and draws it there.
///
/// Emacs puts the margin in a *window* margin, outside the text area
/// entirely, so a summary can never run into it. A TUI has one grid, so
/// the equivalent is to reserve those columns and pad - or truncate - the
/// text into what is left.
fn append_margin(
    spans: &mut Vec<Span<'static>>,
    margin: Option<MarginSpec>,
    author: &str,
    date: i64,
    theme: &Theme,
) {
    let Some(spec) = margin else { return };
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    let text_width = spec
        .total_width
        .saturating_sub(crate::margin::width(spec.margin));
    if used > text_width {
        truncate_spans(spans, text_width);
    } else {
        spans.push(Span::raw(" ".repeat(text_width - used)));
    }
    spans.push(Span::styled(
        crate::margin::render(spec.margin, author, date, spec.now),
        Style::default().fg(theme.disabled),
    ));
}

pub(crate) fn cherry_header_lines(
    head: &str,
    head_summary: &str,
    upstream: &str,
    upstream_summary: &str,
    theme: &Theme,
) -> Vec<Line<'static>> {
    vec![
        header_line("Head:", head, theme.head_branch, head_summary),
        header_line("Upstream:", upstream, theme.upstream, upstream_summary),
    ]
}

pub(crate) fn revision_header_line(refs: &[String], sha: &str, theme: &Theme) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = refs
        .iter()
        .map(|name| Span::styled(format!("{name} "), Style::default().fg(theme.head_branch)))
        .collect();
    spans.push(Span::raw(sha.to_string()));
    Line::from(spans)
}

pub(crate) fn log_header_line(subject: &str, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        subject.to_string(),
        Style::default()
            .fg(theme.section_header)
            .add_modifier(Modifier::BOLD),
    ))
}

/// The status word shown before a file's path.
pub(crate) fn change_kind_word(kind: wagit_domain::types::ChangeKind) -> &'static str {
    use wagit_domain::types::ChangeKind;
    match kind {
        // Widths match Magit's `magit-format-file-default`, which pads the
        // status word to 11 columns (`%-11s`) before the filename. Magit
        // has no distinct "copied" word - a `copy from`/`copy to` diff
        // header is labeled "new file" too, same as `Added`.
        ChangeKind::Added | ChangeKind::Copied => "new file   ",
        ChangeKind::Modified => "modified   ",
        ChangeKind::Deleted => "deleted    ",
        ChangeKind::Renamed => "renamed    ",
        ChangeKind::Untracked => "",
        // Magit's conflict wash (`magit-diff-wash-diff`'s "* Unmerged
        // path" branch) always uses the literal word "unmerged" here - the
        // specific reason is a `change_kind_suffix` appended after the
        // filename instead, not a variant word in this column.
        ChangeKind::Conflict(_) => "unmerged   ",
    }
}

/// The ` (reason)` suffix Magit appends after a conflicted file's name -
/// e.g. `unmerged   path (both deleted)`. Empty for the both-modified case,
/// matching Magit's own `(?U ?U) ""` mapping (a plain two-way conflict
/// needs no extra annotation), and for every non-conflict `ChangeKind`.
pub(crate) fn change_kind_suffix(kind: wagit_domain::types::ChangeKind) -> &'static str {
    use wagit_domain::types::{ChangeKind, ConflictReason};
    match kind {
        ChangeKind::Conflict(reason) => match reason {
            ConflictReason::BothDeleted => " (both deleted)",
            ConflictReason::AddedByUs => " (added by us)",
            ConflictReason::DeletedByThem => " (deleted by them)",
            ConflictReason::AddedByThem => " (added by them)",
            ConflictReason::DeletedByUs => " (deleted by us)",
            ConflictReason::BothAdded => " (both added)",
            ConflictReason::BothModified => "",
        },
        _ => "",
    }
}

/// How a diff line is painted: foreground, the wash behind it, whether it
/// is bold, and the colours refinement uses inside it.
///
/// Two tiers, mirroring magit's `magit-diff-added` / `-added-highlight`
/// pair: the resting one blends the add/remove colour barely 10% into the
/// background, and the one for the hunk point is in doubles that, restores
/// full saturation and adds bold. Nothing here is full-width on its own -
/// `diff_row_style` hands the wash to the `ListItem`, which is what makes
/// it extend across the whole row the way Emacs' `:extend t` does.
struct DiffFace {
    fg: Color,
    bg: Option<Color>,
    bold: bool,
    marker: &'static str,
    refine_fg: Color,
    refine_bg: Color,
}

fn diff_face(kind: LineKind, highlighted: bool, theme: &Theme) -> DiffFace {
    match (kind, highlighted) {
        // Context carries no wash at all in its resting state - it is
        // *dimmed* instead, which is what lets a changed line stand out
        // without a loud background behind it.
        (LineKind::Context, false) => DiffFace {
            fg: theme.diff_context,
            bg: None,
            bold: false,
            marker: " ",
            refine_fg: theme.diff_context,
            refine_bg: theme.diff_context,
        },
        (LineKind::Context, true) => DiffFace {
            fg: theme.diff_context_highlight,
            bg: Some(theme.diff_context_highlight_bg),
            bold: false,
            marker: " ",
            refine_fg: theme.diff_context_highlight,
            refine_bg: theme.diff_context_highlight_bg,
        },
        (LineKind::Add, false) => DiffFace {
            fg: theme.diff_add,
            bg: Some(theme.diff_add_bg),
            bold: false,
            marker: "+",
            refine_fg: theme.diff_refine_add_fg,
            refine_bg: theme.diff_refine_add_bg,
        },
        (LineKind::Add, true) => DiffFace {
            fg: theme.diff_add_highlight,
            bg: Some(theme.diff_add_bg_highlight),
            bold: true,
            marker: "+",
            refine_fg: theme.diff_refine_add_fg,
            refine_bg: theme.diff_refine_add_bg,
        },
        (LineKind::Del, false) => DiffFace {
            fg: theme.diff_del,
            bg: Some(theme.diff_del_bg),
            bold: false,
            marker: "-",
            refine_fg: theme.diff_refine_del_fg,
            refine_bg: theme.diff_refine_del_bg,
        },
        // Ours reads as a removal and theirs as an addition, because that
        // is literally how Magit defines them: `magit-diff-our` inherits
        // `magit-diff-removed`, `magit-diff-their` inherits
        // `magit-diff-added`. Only the base gets a colour of its own.
        (LineKind::Our, highlighted) => diff_face(LineKind::Del, highlighted, theme),
        (LineKind::Their, highlighted) => diff_face(LineKind::Add, highlighted, theme),
        (LineKind::Base, false) => DiffFace {
            fg: theme.diff_base,
            bg: Some(theme.diff_base_bg),
            bold: false,
            marker: " ",
            refine_fg: theme.diff_base,
            refine_bg: theme.diff_base_bg,
        },
        (LineKind::Base, true) => DiffFace {
            fg: theme.diff_base_highlight,
            bg: Some(theme.diff_base_bg_highlight),
            bold: true,
            marker: " ",
            refine_fg: theme.diff_base_highlight,
            refine_bg: theme.diff_base_bg_highlight,
        },
        // The marker lines. Magit inverts these into light bands with dark
        // text - the one place in a diff where the background is the point,
        // as with a hunk heading.
        (LineKind::OurHeading, _) => {
            heading_face(theme.conflict_our_heading, theme.conflict_our_heading_bg)
        }
        (LineKind::BaseHeading, _) => {
            heading_face(theme.conflict_base_heading, theme.conflict_base_heading_bg)
        }
        (LineKind::TheirHeading, _) => heading_face(
            theme.conflict_their_heading,
            theme.conflict_their_heading_bg,
        ),
        (LineKind::Del, true) => DiffFace {
            fg: theme.diff_del_highlight,
            bg: Some(theme.diff_del_bg_highlight),
            bold: true,
            marker: "-",
            refine_fg: theme.diff_refine_del_fg,
            refine_bg: theme.diff_refine_del_bg,
        },
        // `\ No newline at end of file` wears a context line's face and
        // its own sign - `magit-section-paint` tests for `+` and `-` and
        // falls through to `magit-diff-context` for everything else,
        // which is where this line lands.
        (LineKind::NoNewline, highlighted) => DiffFace {
            marker: "\\",
            ..diff_face(LineKind::Context, highlighted, theme)
        },
    }
}

fn heading_face(fg: Color, bg: Color) -> DiffFace {
    DiffFace {
        fg,
        bg: Some(bg),
        bold: false,
        marker: " ",
        refine_fg: fg,
        refine_bg: bg,
    }
}

/// The wash to hand a whole `ListItem`, so ratatui paints it across the
/// full row width (`buf.set_style(row_area, item_style)`) rather than
/// stopping where the text does. Emacs gets this from `:extend t`; here it
/// has to be the item's style, since a `Span`'s background only covers its
/// own characters.
pub(crate) fn diff_row_style(kind: LineKind, highlighted: bool, theme: &Theme) -> Style {
    match diff_face(kind, highlighted, theme).bg {
        Some(bg) => Style::default().bg(bg),
        None => Style::default(),
    }
}

/// Digits needed by the widest line number anywhere in the buffer.
///
/// Measured across every diff row rather than per hunk or per file, so the
/// code column starts at the same offset the whole way down - a gutter
/// that widened at the first four-digit hunk would make the text jump
/// sideways while scrolling.
pub(crate) fn gutter_width(rows: &[Row]) -> usize {
    let widest = rows
        .iter()
        .filter_map(|row| match row {
            Row::DiffLine {
                old_lineno,
                new_lineno,
                ..
            } => Some(old_lineno.unwrap_or(0).max(new_lineno.unwrap_or(0))),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    widest.to_string().len().max(2)
}

/// A line number, right-aligned in the gutter - or that many spaces when
/// the line doesn't exist on this side of the diff (an added line has no
/// old number, a removed line no new one).
fn gutter_cell(lineno: Option<u32>, width: usize) -> String {
    match lineno {
        Some(n) => format!("{n:>width$}"),
        None => " ".repeat(width),
    }
}

/// The one-column strip before the gutter, holding `>` on the row point is
/// on.
///
/// Diff rows can't mark point the way every other row does - with a
/// background - because inside a hunk the background already means
/// "added"/"removed". So point gets a glyph here instead, and the row's
/// diff colours are left to say what they were saying.
fn cursor_cell(is_cursor: bool) -> &'static str {
    if is_cursor { ">" } else { " " }
}

/// Splits `text` into styled spans, giving the byte ranges in `refine` the
/// refinement colours and everything else the line's own face. Ranges are
/// ordered and disjoint (see `refine::refine_hunk`), so one pass suffices.
fn refined_spans(
    text: &str,
    refine: &[(usize, usize)],
    face: &DiffFace,
    base: Style,
) -> Vec<Span<'static>> {
    let refined = Style::default().fg(face.refine_fg).bg(face.refine_bg);
    let mut spans = Vec::new();
    let mut at = 0;
    for &(start, end) in refine {
        if start > at {
            spans.push(Span::styled(text[at..start].to_string(), base));
        }
        spans.push(Span::styled(text[start..end].to_string(), refined));
        at = end;
    }
    if at < text.len() || spans.is_empty() {
        spans.push(Span::styled(text[at..].to_string(), base));
    }
    spans
}

/// One diff line: cursor cell, old/new gutter, the `-`/`+`/` ` marker, and
/// the text with its changed words picked out.
///
/// The marker takes the line's own colour rather than one of its own,
/// because in magit it isn't a separate column at all - it's the first
/// character of the diff line, wearing whatever face the line wears.
#[allow(clippy::too_many_arguments)]
pub(crate) fn diff_line_spans(
    kind: LineKind,
    text: &str,
    old_lineno: Option<u32>,
    new_lineno: Option<u32>,
    refine: &[(usize, usize)],
    highlighted: bool,
    is_cursor: bool,
    gutter: usize,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let face = diff_face(kind, highlighted, theme);
    let mut base = Style::default().fg(face.fg);
    if let Some(bg) = face.bg {
        base = base.bg(bg);
    }
    if face.bold {
        base = base.add_modifier(Modifier::BOLD);
    }
    let gutter_style = match face.bg {
        Some(bg) => Style::default().fg(theme.gutter).bg(bg),
        None => Style::default().fg(theme.gutter),
    };

    let mut spans = vec![
        Span::styled(cursor_cell(is_cursor).to_string(), gutter_style),
        Span::styled(gutter_cell(old_lineno, gutter), gutter_style),
        Span::styled(" ".to_string(), gutter_style),
        Span::styled(gutter_cell(new_lineno, gutter), gutter_style),
        Span::styled(" ".to_string(), gutter_style),
        Span::styled(face.marker.to_string(), base),
    ];
    spans.extend(refined_spans(text, refine, &face, base));
    spans
}

/// The blank width a diff row spends before its marker, so a hunk header
/// can line its own text up with the lines beneath it.
fn gutter_indent(gutter: usize) -> usize {
    1 + gutter + 1 + gutter + 1
}

/// A hunk header and the wash to hand its row: dark text on a band, which
/// is the one background magit keeps at full strength in a diff. The
/// undiluted accent colour marks the hunk point is in.
fn hunk_header_line(
    header: &str,
    highlighted: bool,
    is_cursor: bool,
    gutter: usize,
    theme: &Theme,
) -> (Line<'static>, Style) {
    let bg = if highlighted {
        theme.hunk_header_highlight_bg
    } else {
        theme.hunk_header_bg
    };
    let mut style = Style::default().fg(theme.hunk_header).bg(bg);
    if highlighted {
        style = style.add_modifier(Modifier::BOLD);
    }
    let indent = " ".repeat(gutter_indent(gutter) - 1);
    let line = Line::from(Span::styled(
        format!("{}{indent}{header}", cursor_cell(is_cursor)),
        style,
    ));
    (line, Style::default().bg(bg))
}

fn cursor_style(is_cursor: bool, theme: &Theme) -> Style {
    if is_cursor {
        Style::default().bg(theme.cursor_bg)
    } else {
        Style::default()
    }
}

/// One outline row, styled: the drawn text and its row-wide style, kept
/// apart from `ListItem` so `render.rs` can horizontally scroll the line
/// (`scroll_line`) before wrapping it, and so the drawn text can be
/// asserted on directly in tests.
///
/// Point is marked two different ways on purpose. Outside a diff the row
/// simply takes `cursor_bg`, which is what `magit-section-highlight` does.
/// Inside one it can't - the background there is already carrying
/// add/remove - so those rows spend a leading column on a `>` instead, and
/// the wash they hand the `ListItem` stays the diff's own.
///
/// The style is the *item's*, not a span's: a diff wash has to reach the
/// full row width, and a `Span`'s background only covers its own
/// characters.
pub(crate) fn row_line(
    row: &Row,
    theme: &Theme,
    gutter: usize,
    is_cursor: bool,
    width: usize,
    margin: Option<MarginSpec>,
) -> (Line<'static>, Style) {
    match row {
        Row::SectionHeader {
            title, expanded, ..
        } => {
            let marker = if *expanded { "v" } else { ">" };
            let line = Line::from(Span::styled(
                format!("{marker} {title}"),
                Style::default()
                    .fg(theme.section_header)
                    .add_modifier(Modifier::BOLD),
            ));
            (line, cursor_style(is_cursor, theme))
        }
        Row::File {
            path,
            kind,
            old_path,
        } => {
            let word = change_kind_word(*kind);
            let suffix = change_kind_suffix(*kind);
            let target = match old_path {
                Some(old) => format!("{old} -> {path}"),
                None => path.clone(),
            };
            // magit-diff-file-heading is bold in the ordinary foreground
            // rather than a colour of its own.
            let line = Line::from(Span::styled(
                format!("{word}{target}{suffix}"),
                Style::default()
                    .fg(theme.file_heading)
                    .add_modifier(Modifier::BOLD),
            ));
            (line, cursor_style(is_cursor, theme))
        }
        Row::Hunk {
            header,
            highlighted,
            ..
        } => hunk_header_line(header, *highlighted, is_cursor, gutter, theme),
        Row::DiffLine {
            kind,
            text,
            old_lineno,
            new_lineno,
            refine,
            highlighted,
        } => {
            let spans = diff_line_spans(
                *kind,
                text,
                *old_lineno,
                *new_lineno,
                refine,
                *highlighted,
                is_cursor,
                gutter,
                theme,
            );
            (
                Line::from(spans),
                diff_row_style(*kind, *highlighted, theme),
            )
        }
        // Indented so its lanes line up under the commit rows', then git's
        // string verbatim. The margin's columns stay reserved but blank -
        // magit puts a `magit-make-margin-overlay` on these lines, which
        // draws an empty margin rather than none.
        Row::GraphLine { graph, pad } => {
            let spans = vec![
                Span::raw(" ".repeat(*pad)),
                Span::styled(graph.clone(), Style::default().fg(theme.log_graph)),
            ];
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
        Row::Commit {
            sha,
            summary,
            decoration,
            author,
            date,
            graph,
        } => {
            // Magit's own order, from `magit-log-wash-rev`: hash, a space,
            // then the graph, then the refs, then the summary. The hash
            // comes *first* because `align` is true whenever `--stat` is
            // off, which it is here - git's raw output has the graph first
            // and magit swaps them.
            let mut spans = vec![
                Span::styled(sha.clone(), Style::default().fg(theme.commit_sha)),
                Span::raw(" "),
            ];
            if !graph.is_empty() {
                // Verbatim, trailing spaces included: git reserves `2n-1`
                // columns for n lanes, so this is deliberately ragged and
                // padding it to a common width would be the bug.
                spans.push(Span::styled(
                    graph.clone(),
                    Style::default().fg(theme.log_graph),
                ));
            }
            if let Some(decoration) = decoration {
                spans.push(Span::styled(
                    decoration.clone(),
                    Style::default().fg(theme.head_branch),
                ));
                spans.push(Span::raw(" "));
            }
            spans.push(Span::raw(summary.clone()));
            // Emacs draws the margin in a *window margin*, which is outside
            // the text area entirely - so the summary can never run into
            // it. A TUI has one grid, so the equivalent is to reserve the
            // margin's columns at the right edge and pad (or truncate) the
            // text into what's left.
            append_margin(&mut spans, margin, author, *date, theme);
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
        // `path…  |  N ++++----`, which is what `git diff --stat` prints
        // and magit shows verbatim. The bar is scaled to the columns left
        // over after the path and count, as git scales it to the terminal -
        // a file with one changed line still gets one mark, so a large
        // commit does not render a column of blanks.
        Row::DiffStatFile {
            path,
            added,
            removed,
            widest,
        } => {
            let total = added + removed;
            let width = width.max(40);
            let path_width = (width / 2).clamp(20, 60);
            let bar_budget = width.saturating_sub(path_width + 8).clamp(1, 40);
            // git scales every bar against the widest change in the block,
            // not against its own count, so the biggest file fills the
            // budget and the rest are drawn in proportion to it. A file with
            // any change at all keeps one mark rather than rounding away.
            let marks = if *widest <= bar_budget {
                total
            } else {
                // Rounded, not truncated: git gives a 13-line change beside a
                // 338-line one two marks (`+-`), and truncating gives one.
                ((total * bar_budget * 2 + *widest) / ((*widest).max(1) * 2)).max(1)
            };
            let plus = if *added == 0 {
                0
            } else {
                ((added * marks) / total.max(1)).max(1)
            };
            let minus = marks
                .saturating_sub(plus)
                .min(if *removed == 0 { 0 } else { marks });
            let mut spans = vec![
                Span::raw(format!("{:<path_width$} ", fit_path(path, path_width))),
                Span::raw(format!("| {total:>4} ")),
            ];
            spans.push(Span::styled(
                "+".repeat(plus),
                Style::default().fg(theme.diff_add),
            ));
            spans.push(Span::styled(
                "-".repeat(minus),
                Style::default().fg(theme.diff_del),
            ));
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
        // A refs-buffer row, in magit's own column order:
        //
        //     <focus> <name><ahead> <pad> <behind><upstream> <summary>
        //
        // `behind` is printed *after* the padding but counted *into* it -
        // `magit-refs--format-local-branches` measures
        // `branch + u:ahead + u:behind` and then emits them in that order,
        // so a branch behind its upstream shifts the rest of its own row
        // right. That is what a real buffer shows; evening it up would be
        // the divergence.
        // Magit's cherry line: the indent (only in a refs buffer showing
        // commit counts), the `+`/`-` marker, the hash, then the summary.
        // `magit-cherry-equivalent` marks a commit whose patch is already
        // on the focus side - a cherry-pick or a rebase leaves those.
        Row::Cherry {
            equivalent,
            sha,
            summary,
            indent,
            author,
            date,
        } => {
            let marker_style = if *equivalent {
                Style::default().fg(theme.upstream)
            } else {
                Style::default().fg(theme.diff_del)
            };
            let mut spans = vec![
                Span::raw(" ".repeat(*indent)),
                Span::styled(if *equivalent { "- " } else { "+ " }, marker_style),
                Span::styled(format!("{sha} "), Style::default().fg(theme.commit_sha)),
                Span::raw(summary.clone()),
            ];
            // `magit-log-wash-rev` draws a margin on a cherry row too. The
            // cherry buffer's is on and the refs buffer's is not, and which
            // is which arrives already resolved.
            append_margin(&mut spans, margin, author, *date, theme);
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
        Row::Ref {
            kind,
            name,
            focus,
            focus_width,
            ahead,
            behind,
            upstream,
            upstream_gone,
            summary,
            pad,
        } => {
            // `magit-refs--format-focus-column` formats into
            // `(format "%%%ss " width)` - right-aligned in `width` columns,
            // then one separating space. The marker is left-aligned inside
            // that field because magit pads it out itself before the
            // right-alignment sees it, which makes the alignment a no-op.
            let (cell, cell_style) = match focus {
                RefFocus::Marked { head } => (
                    format!(
                        "{}{}",
                        if *head { "@" } else { "*" },
                        " ".repeat(focus_width.saturating_sub(1))
                    ),
                    Style::default().fg(theme.section_header),
                ),
                RefFocus::Count { ahead, behind } => {
                    // Ahead is checked first, so a ref both ahead of and
                    // behind the focus reports only how far ahead it is.
                    let text = if *ahead > 0 {
                        format!("<{ahead}")
                    } else if *behind > 0 {
                        format!("{behind}>")
                    } else {
                        "=".to_string()
                    };
                    (
                        format!("{text:>width$}", width = *focus_width),
                        Style::default().fg(theme.disabled),
                    )
                }
                RefFocus::Blank => (" ".repeat(*focus_width), Style::default()),
            };
            let is_focus = matches!(focus, RefFocus::Marked { .. });
            let name_style = match (kind, is_focus) {
                (RefKind::Local, true) => Style::default().fg(theme.branch_current),
                (RefKind::Local, false) => Style::default().fg(theme.head_branch),
                (RefKind::Remote, _) => Style::default().fg(theme.upstream),
                (RefKind::Tag, _) => Style::default().fg(theme.tag),
            };
            let shown = if name.is_empty() {
                "(detached)".to_string()
            } else {
                name.clone()
            };
            let mut spans = vec![
                Span::styled(format!("{cell} "), cell_style),
                Span::styled(shown, name_style),
            ];
            if *ahead > 0 {
                spans.push(Span::styled(
                    format!("{ahead}>"),
                    Style::default().fg(theme.disabled),
                ));
            }
            spans.push(Span::raw(" ".repeat(*pad)));
            if *behind > 0 {
                spans.push(Span::styled(
                    format!("<{behind}"),
                    Style::default().fg(theme.disabled),
                ));
            }
            if let Some(upstream) = upstream {
                // Magit keeps a `[gone]` upstream and reddens it: the
                // configuration is still there, and that is the fact worth
                // showing.
                let style = if *upstream_gone {
                    Style::default().fg(theme.status_error)
                } else {
                    Style::default().fg(theme.upstream)
                };
                spans.push(Span::styled(format!("{upstream} "), style));
            }
            spans.push(Span::raw(summary.clone()));
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
        Row::Stash { index, message } => (
            Line::from(format!("stash@{{{index}}} {message}")),
            cursor_style(is_cursor, theme),
        ),
        // Magit prints the exit code right-aligned in three columns and
        // reddens a non-zero one, then the command as a section heading.
        Row::Process {
            code,
            command,
            expanded,
        } => {
            let marker = if *expanded { "v" } else { ">" };
            let code_style = if *code == 0 {
                Style::default().fg(theme.commit_sha)
            } else {
                Style::default().fg(theme.status_error)
            };
            let line = Line::from(vec![
                Span::styled(format!("{marker} {code:>3} "), code_style),
                Span::styled(
                    command.clone(),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
            ]);
            (line, cursor_style(is_cursor, theme))
        }
        Row::Output { text } => (
            Line::from(Span::styled(
                format!("      {text}"),
                Style::default().fg(theme.diff_context),
            )),
            Style::default(),
        ),
        // Magit gives these labels no face at all - checked against a real
        // revision buffer's text properties, where every header line comes
        // back `nil`. The 12-column gutter is what lines the values up.
        Row::RevisionField { label, value } => (
            Line::from(format!("{label:<12}{value}")),
            cursor_style(is_cursor, theme),
        ),
        Row::MessageLine { text } => (Line::from(text.clone()), cursor_style(is_cursor, theme)),
        Row::Empty => (
            Line::from(Span::styled(
                "(empty)",
                Style::default().fg(theme.diff_context),
            )),
            cursor_style(is_cursor, theme),
        ),
        Row::Spacer => (Line::from(""), Style::default()),
    }
}

/// How many columns to drop from the left of every row so the selected
/// row's tail becomes visible, when that row is wider than the viewport.
///
/// Real Magit doesn't wrap either - `magit-section-mode` sets
/// `truncate-lines t` in every buffer it derives, checked directly against
/// the source rather than assumed - and gets away with it because Emacs'
/// own redisplay scrolls a window horizontally to keep point on screen once
/// a truncated line runs past the edge. wagit has no intra-line point (the
/// cursor moves row to row, not left/right within one), so "point is on
/// this line" is read as "this row is selected", and the scroll is the
/// minimum needed to bring its own tail flush to the right edge - the same
/// minimal-scroll shape the vertical scroll already follows (see
/// `render.rs`'s note on dropping `scroll_padding`).
pub(crate) fn hscroll_for_selection(
    lines: &[(Line<'static>, Style)],
    selected: Option<usize>,
    width: usize,
) -> usize {
    let Some(line) = selected.and_then(|index| lines.get(index)) else {
        return 0;
    };
    line.0.width().saturating_sub(width)
}

/// Drops the leftmost `hscroll` columns from a line, splitting the one span
/// the cut falls inside if it isn't span-aligned. Applied to every row
/// uniformly, as Emacs' own window-wide hscroll is - a short row can end up
/// entirely scrolled past and show nothing, which is the real shape a
/// window-wide hscroll has, not a bug in this one.
pub(crate) fn scroll_line(line: Line<'static>, hscroll: usize) -> Line<'static> {
    if hscroll == 0 {
        return line;
    }
    let mut remaining = hscroll;
    let mut kept: Vec<Span<'static>> = Vec::new();
    for span in line.spans {
        let len = span.content.chars().count();
        if len <= remaining {
            remaining -= len;
            continue;
        }
        let text: String = span.content.chars().skip(remaining).collect();
        kept.push(Span::styled(text, span.style));
        remaining = 0;
    }
    Line::from(kept)
}

/// Turns a `modal_view::grouped()` view into styled `Line`s: title, then
/// switches (checkbox + label) if any, then the column grid from
/// `grid::layout_groups`. Group header cells (from `layout_groups`'
/// `is_group_header` flag) are bold; everything else plain.
/// A path cut to `width` columns from the *left*, the way `git diff --stat`
/// elides one: `.../crates/wagit-render/src/view.rs`. The tail is
/// what identifies a file, so the head is what goes.
fn fit_path(path: &str, width: usize) -> String {
    if path.chars().count() <= width {
        return path.to_string();
    }
    let keep = width.saturating_sub(3);
    let tail: String = path
        .chars()
        .skip(path.chars().count().saturating_sub(keep))
        .collect();
    format!("...{tail}")
}

/// Everything a commit row needs to place its margin: the margin's own
/// shape (from the session, since which buffer is showing decides it), how
/// wide the row is, and the instant to measure ages against.
///
/// `now` is passed in rather than read per row so that every row in a frame
/// agrees, and so `margin::render` stays pure.
#[derive(Clone, Copy)]
pub(crate) struct MarginSpec {
    pub margin: wagit_view::Margin,
    pub total_width: usize,
    pub now: i64,
}

/// Cuts a row's spans down to `width` columns, ellipsising the last one
/// that survives. Only a commit row needs this - it is the one row that has
/// to leave space for something drawn after it.
fn truncate_spans(spans: &mut Vec<Span<'static>>, width: usize) {
    let mut remaining = width;
    let mut kept: Vec<Span<'static>> = Vec::new();
    for span in spans.drain(..) {
        let len = span.content.chars().count();
        if len <= remaining {
            remaining -= len;
            kept.push(span);
            continue;
        }
        if remaining > 0 {
            let text: String = span.content.chars().take(remaining - 1).collect();
            kept.push(Span::styled(format!("{text}…"), span.style));
        }
        break;
    }
    *spans = kept;
}

/// Splits a grid cell into its key and the rest. A cell is `"<key>  <help>"`
/// (see `grid::layout_groups`), so the key is everything before the first
/// double space - not just the first character, since Magit binds
/// multi-keystroke rows like `fu` and `pp`. A cell that starts with a space
/// (a blank continuation) has no key.
fn split_key(text: &str) -> (String, String) {
    match text.find("  ") {
        Some(end) if end > 0 => (text[..end].to_string(), text[end..].to_string()),
        _ => (String::new(), text.to_string()),
    }
}

/// A switch's label, with a value-carrying option's current value in place
/// of the argument hint.
///
/// Transient renders an option in a column of its own: the bare argument
/// (`--grep=`) while unset, the argument with its value concatenated
/// (`--grep=fixup`) once set. wagit's rows lead with a checkbox and bake
/// the argument into the label's trailing parentheses, which already reads
/// as transient's unset form - so a set value *replaces* that group rather
/// than following it. Appending instead gave
/// `Limit number of commits (-n256) (256)`.
fn switch_label(switch: &wagit_view::SwitchRow) -> String {
    let Some(value) = &switch.value else {
        return switch.label.to_string();
    };
    let stem = switch
        .label
        .rfind(" (")
        .map_or(switch.label, |at| &switch.label[..at]);
    format!("{stem} ({value})")
}

pub(crate) fn grouped_view_lines(
    modal: &ModalView<'_>,
    theme: &Theme,
    width: usize,
    height: usize,
) -> Vec<Line<'static>> {
    let ModalView::Transient {
        title,
        switches,
        groups,
    } = modal
    else {
        return Vec::new();
    };
    let mut lines = vec![Line::from(Span::styled(
        *title,
        Style::default().add_modifier(Modifier::BOLD),
    ))];
    let mut switch_height = 0usize;
    // The dispatch popup's sole group is named after the popup, so its
    // heading would print the title twice. Only suppress in that case: the
    // log popup also has a group called "Log", but among four others, and
    // blanking it there just leaves one column unlabelled.
    let sole_group = groups.len() == 1;
    let suppress_heading = |g: &str| {
        if sole_group && g == *title {
            String::new()
        } else {
            g.to_string()
        }
    };

    if !switches.is_empty() {
        lines.push(Line::from(""));
        // Grouped and packed like the action rows. Magit's log popup splits
        // its eighteen switches over four titled columns; laying them out
        // one per line made that popup three times taller than Magit's.
        let mut switch_groups: Vec<(&str, Vec<(String, crate::grid::CellKind)>)> = Vec::new();
        for switch in switches {
            let mark = if switch.on { "x" } else { " " };
            let kind = if switch.supported {
                crate::grid::CellKind::Enabled
            } else {
                crate::grid::CellKind::Disabled
            };
            let label = switch_label(switch);
            let cell = (format!("[{mark}] {}  {label}", switch.chord), kind);
            match switch_groups.iter_mut().find(|(g, _)| *g == switch.group) {
                Some((_, cells)) => cells.push(cell),
                None => switch_groups.push((switch.group, vec![cell])),
            }
        }
        // Switches take what they need up to half the budget; the action
        // grid gets whatever is left, measured rather than guessed.
        let switch_rows = crate::grid::layout_columns(
            &switch_groups,
            width.saturating_sub(2),
            (height / 2).max(3),
        );
        switch_height = switch_rows.len();
        for row in switch_rows {
            let spans: Vec<Span<'static>> = row
                .into_iter()
                .map(|(text, kind)| {
                    let style = match kind {
                        crate::grid::CellKind::Header => Style::default()
                            .fg(theme.section_header)
                            .add_modifier(Modifier::BOLD),
                        crate::grid::CellKind::Enabled => Style::default(),
                        crate::grid::CellKind::Disabled => Style::default().fg(theme.disabled),
                    };
                    Span::styled(text, style)
                })
                .collect();
            lines.push(Line::from(spans));
        }
    }

    if !groups.is_empty() {
        lines.push(Line::from(""));
        // `grid` lays out borrowed titles; `GroupedView` owns them, since a
        // group label can be built per-open from the transient's subject.
        let headings: Vec<String> = groups.iter().map(|(g, _)| suppress_heading(g)).collect();
        let columns: Vec<(&str, Vec<(&str, &str, bool)>)> = groups
            .iter()
            .zip(&headings)
            .map(|((_, rows), h)| {
                let rows = rows
                    .iter()
                    .map(|(key, help, on)| (*key, help.as_str(), *on))
                    .collect();
                (h.as_str(), rows)
            })
            .collect();
        let action_budget = height.saturating_sub(switch_height).max(3);
        for row in crate::grid::layout_groups(&columns, width.saturating_sub(2), action_budget) {
            // Magit colours the key column (`transient-key`) and leaves the
            // description in the default face, so a row's key is what your
            // eye lands on. A cell is "<key>  <help>", so the key is the
            // leading character - headers have none.
            let mut spans: Vec<Span<'static>> = Vec::new();
            for (text, kind) in row {
                match kind {
                    crate::grid::CellKind::Header => spans.push(Span::styled(
                        text,
                        Style::default()
                            .fg(theme.section_header)
                            .add_modifier(Modifier::BOLD),
                    )),
                    crate::grid::CellKind::Enabled => {
                        let (key, rest) = split_key(&text);
                        spans.push(Span::styled(key, Style::default().fg(theme.popup_key)));
                        spans.push(Span::raw(rest));
                    }
                    // A row wagit can't run is dimmed whole, key included -
                    // colouring its key would advertise a live binding.
                    crate::grid::CellKind::Disabled => {
                        spans.push(Span::styled(text, Style::default().fg(theme.disabled)))
                    }
                }
            }
            lines.push(Line::from(spans));
        }
    }

    lines.push(Line::from("esc  cancel"));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use wagit_domain::types::{Branch, ChangeKind, ConflictReason};

    fn line_text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    fn branch() -> Branch {
        Branch {
            name: "main".into(),
            unborn: false,
            upstream: None,
            ahead: 0,
            behind: 0,
            head_summary: None,
            upstream_summary: None,
            upstream_rebase: false,
            push_remote: None,
            push_summary: None,
            tag: None,
        }
    }

    /// Closes a coverage gap left by the layered-architecture refactor:
    /// the old `App::header_text()` integration tests (through a
    /// real git repo) had no direct equivalent once `App::header_text()`
    /// was dropped as a `Theme`-dependent rendering method `wagit-app`'s
    /// `App` deliberately doesn't have. `header_lines` is a pure function
    /// of `Branch`+`Theme`, so a unit test here is actually more direct
    /// than the original (no git repo needed to exercise the same logic).
    #[test]
    fn header_shows_head_line_and_merge_push_only_when_those_refs_exist() {
        let mut b = branch();
        // A defensive guard, not a repository state: `status::branch()`
        // sets `head_summary` from the same `head_id` that decides
        // `unborn`, so "born but summary-less" is unconstructible - and a
        // repository *before* its first commit takes the darkness branch
        // above, which is tested on its own. This used to be worded as
        // "no head_summary yet", which described exactly that state and
        // stopped being true when magit's own line landed.
        assert!(
            header_lines(&b, &crate::theme::default_theme()).is_empty(),
            "with nothing resolved there is no line to draw"
        );

        b.head_summary = Some("initial commit".into());
        let lines: Vec<String> = header_lines(&b, &crate::theme::default_theme())
            .iter()
            .map(line_text)
            .collect();
        assert_eq!(lines, vec!["Head:     main initial commit"]);

        b.upstream = Some("origin/main".into());
        b.upstream_summary = Some("initial commit".into());
        let lines: Vec<String> = header_lines(&b, &crate::theme::default_theme())
            .iter()
            .map(line_text)
            .collect();
        assert_eq!(
            lines,
            vec![
                "Head:     main initial commit",
                "Merge:    origin/main initial commit"
            ]
        );
    }

    #[test]
    fn header_shows_rebase_instead_of_merge_when_the_branch_pulls_via_rebase() {
        let mut b = branch();
        b.head_summary = Some("initial commit".into());
        b.upstream = Some("origin/main".into());
        b.upstream_summary = Some("initial commit".into());
        b.upstream_rebase = true;

        let lines: Vec<String> = header_lines(&b, &crate::theme::default_theme())
            .iter()
            .map(line_text)
            .collect();
        assert_eq!(
            lines,
            vec![
                "Head:     main initial commit",
                "Rebase:   origin/main initial commit"
            ]
        );
    }

    fn theme() -> Theme {
        crate::theme::default_theme()
    }

    fn switch(label: &'static str, value: Option<&str>) -> wagit_view::SwitchRow {
        wagit_view::SwitchRow {
            group: "Commit limiting",
            chord: "-n",
            label,
            supported: true,
            on: value.is_some(),
            value: value.map(str::to_string),
        }
    }

    /// A set value replaces the argument hint baked into the label rather
    /// than following it - otherwise magit's own `-n` description renders
    /// as "Limit number of commits (-n256) (256)".
    #[test]
    fn a_set_value_replaces_the_labels_argument_hint() {
        let row = switch("Limit number of commits (-n256)", Some("50"));

        assert_eq!(switch_label(&row), "Limit number of commits (50)");
    }

    /// Unset, the hint stays: it is what says *what the option does*, and
    /// it already reads as transient's own unset form.
    #[test]
    fn an_unset_option_keeps_its_argument_hint() {
        let row = switch("Search messages (--grep)", None);

        assert_eq!(switch_label(&row), "Search messages (--grep)");
    }

    /// `magit-log-wash-rev` inserts the hash, a space, then the graph, then
    /// the summary - the hash first because `align` is true whenever
    /// `--stat` is off. Git's own output has the graph first; magit swaps
    /// them, and so does this.
    #[test]
    fn a_commit_row_draws_its_lanes_between_the_hash_and_the_summary() {
        let row = Row::Commit {
            sha: "a4f06f2e51be".into(),
            summary: "Merge side".into(),
            decoration: None,
            author: "developer".into(),
            date: 0,
            graph: "*   ".into(),
        };

        let (line, _) = row_line(&row, &theme(), 0, false, 80, None);

        assert_eq!(line_text(&line), "a4f06f2e51be *   Merge side");
    }

    /// A fork/join line is indented by `(1+ abbrev)` spaces so its lanes
    /// sit in the same columns as the commit rows' - 12-character hashes
    /// here, so the lanes start at column 13 in both.
    #[test]
    fn a_fork_line_indents_its_lanes_under_the_commit_rows() {
        let commit = Row::Commit {
            sha: "a4f06f2e51be".into(),
            summary: "Merge side".into(),
            decoration: None,
            author: "developer".into(),
            date: 0,
            graph: "*   ".into(),
        };
        let fork = Row::GraphLine {
            graph: "|\\  ".into(),
            pad: 13,
        };

        let (commit, _) = row_line(&commit, &theme(), 0, false, 80, None);
        let (fork, _) = row_line(&fork, &theme(), 0, false, 80, None);

        let lanes_at = |text: &str| text.find(['*', '|']).expect("a lane");
        assert_eq!(
            lanes_at(&line_text(&commit)),
            lanes_at(&line_text(&fork)),
            "{:?} vs {:?}",
            line_text(&commit),
            line_text(&fork)
        );
    }

    fn spans_text(spans: &[Span<'_>]) -> String {
        spans.iter().map(|s| s.content.as_ref()).collect()
    }

    fn diff_row(kind: LineKind, text: &str, old: Option<u32>, new: Option<u32>) -> Row {
        Row::DiffLine {
            kind,
            text: text.into(),
            old_lineno: old,
            new_lineno: new,
            refine: Vec::new(),
            highlighted: false,
        }
    }

    /// A context line exists on both sides, so both columns are filled.
    #[test]
    fn a_context_line_shows_both_line_numbers_in_the_gutter() {
        let spans = diff_line_spans(
            LineKind::Context,
            "let x = 1;",
            Some(8),
            Some(9),
            &[],
            false,
            false,
            2,
            &theme(),
        );
        assert_eq!(spans_text(&spans), "  8  9  let x = 1;");
    }

    /// An added line has no old number and a removed one has no new
    /// number - the column is blanked rather than filled with something
    /// invented, so the eye can tell which side a line came from without
    /// reading the marker.
    #[test]
    fn a_line_present_on_only_one_side_blanks_the_other_column() {
        let added = diff_line_spans(
            LineKind::Add,
            "let x = 1;",
            None,
            Some(9),
            &[],
            false,
            false,
            2,
            &theme(),
        );
        assert_eq!(spans_text(&added), "     9 +let x = 1;");

        let removed = diff_line_spans(
            LineKind::Del,
            "let x = 1;",
            Some(8),
            None,
            &[],
            false,
            false,
            2,
            &theme(),
        );
        assert_eq!(spans_text(&removed), "  8    -let x = 1;");
    }

    #[test]
    fn the_gutter_is_sized_for_the_widest_line_number_in_the_whole_buffer() {
        let rows = vec![
            diff_row(LineKind::Context, "a", Some(9), Some(9)),
            diff_row(LineKind::Add, "b", None, Some(1204)),
        ];
        assert_eq!(gutter_width(&rows), 4);

        // Never narrower than two columns, so a short file's diff doesn't
        // sit at a different indent from a long one's.
        let short = vec![diff_row(LineKind::Context, "a", Some(1), Some(1))];
        assert_eq!(gutter_width(&short), 2);

        // A buffer with no diff rows at all still answers.
        assert_eq!(gutter_width(&[]), 2);
    }

    /// Inside a hunk the background already means added/removed, so point
    /// can't be marked with one. It gets the leading column instead.
    #[test]
    fn point_on_a_diff_row_is_marked_with_a_glyph_rather_than_a_background() {
        let spans = diff_line_spans(
            LineKind::Add,
            "x",
            None,
            Some(9),
            &[],
            true,
            true,
            2,
            &theme(),
        );
        assert!(
            spans_text(&spans).starts_with('>'),
            "{}",
            spans_text(&spans)
        );

        let unselected = diff_line_spans(
            LineKind::Add,
            "x",
            None,
            Some(9),
            &[],
            true,
            false,
            2,
            &theme(),
        );
        assert!(unselected_text_starts_blank(&unselected));
    }

    fn unselected_text_starts_blank(spans: &[Span<'_>]) -> bool {
        spans_text(spans).starts_with(' ')
    }

    /// The whole point of dropping the loud band: context is carried by a
    /// dimmed foreground and nothing behind it.
    #[test]
    fn a_resting_context_line_is_dimmed_and_paints_no_background() {
        let theme = theme();
        assert_eq!(
            diff_row_style(LineKind::Context, false, &theme),
            Style::default()
        );

        let spans = diff_line_spans(
            LineKind::Context,
            "x",
            Some(1),
            Some(1),
            &[],
            false,
            false,
            2,
            &theme,
        );
        let text_span = spans.last().unwrap();
        assert_eq!(text_span.style.fg, Some(theme.diff_context));
        assert_eq!(text_span.style.bg, None);
    }

    /// Added and removed lines hand their wash to the `ListItem`, which is
    /// what makes it run the full width of the row the way `:extend t`
    /// does in Emacs.
    #[test]
    fn a_changed_line_hands_its_wash_to_the_whole_row() {
        let theme = theme();
        assert_eq!(
            diff_row_style(LineKind::Add, false, &theme),
            Style::default().bg(theme.diff_add_bg)
        );
        assert_eq!(
            diff_row_style(LineKind::Del, false, &theme),
            Style::default().bg(theme.diff_del_bg)
        );
    }

    /// magit-diff-added-highlight over magit-diff-added: full saturation,
    /// a wash twice as strong, and bold - so which hunk point is in is
    /// legible from the diff colours themselves.
    #[test]
    fn the_hunk_point_is_in_draws_in_the_highlight_tier() {
        let theme = theme();
        assert_eq!(
            diff_row_style(LineKind::Add, true, &theme),
            Style::default().bg(theme.diff_add_bg_highlight)
        );

        let spans = diff_line_spans(
            LineKind::Add,
            "x",
            None,
            Some(9),
            &[],
            true,
            false,
            2,
            &theme,
        );
        let text_span = spans.last().unwrap();
        assert_eq!(text_span.style.fg, Some(theme.diff_add_highlight));
        assert!(text_span.style.add_modifier.contains(Modifier::BOLD));
    }

    /// Refinement is the one place a solid block is wanted - and only
    /// there. The unchanged parts of the same line keep the line's face.
    #[test]
    fn only_the_refined_words_take_the_inverse_video_block() {
        let theme = theme();
        let spans = diff_line_spans(
            LineKind::Del,
            "let x = 1;",
            Some(8),
            None,
            &[(4, 5)],
            true,
            false,
            2,
            &theme,
        );

        let refined: Vec<&Span> = spans
            .iter()
            .filter(|s| s.style.bg == Some(theme.diff_refine_del_bg))
            .collect();
        assert_eq!(refined.len(), 1);
        assert_eq!(refined[0].content.as_ref(), "x");
        assert_eq!(refined[0].style.fg, Some(theme.diff_refine_del_fg));

        // and the line still reads as itself
        assert_eq!(spans_text(&spans), "  8    -let x = 1;");
    }

    /// A hunk header is indented to the same column the marker sits in, so
    /// it reads as a heading over the lines beneath rather than hanging
    /// out into the gutter.
    /// A hunk header is indented to the column the marker sits in, so it
    /// reads as a heading over the lines beneath rather than hanging out
    /// into the gutter.
    #[test]
    fn a_hunk_header_is_indented_to_the_width_of_the_gutter() {
        let (line, style) = hunk_header_line("@@ -1,4 +1,4 @@", false, false, 2, &theme());
        assert_eq!(spans_text(&line.spans), "       @@ -1,4 +1,4 @@");
        assert_eq!(style, Style::default().bg(theme().hunk_header_bg));

        // which is exactly where a diff line at the same gutter width puts
        // its marker
        let diff = diff_line_spans(
            LineKind::Add,
            "x",
            None,
            Some(9),
            &[],
            false,
            false,
            2,
            &theme(),
        );
        assert_eq!(spans_text(&diff).find('+'), Some(7));
    }

    #[test]
    fn the_hunk_point_is_in_takes_the_undiluted_band_and_marks_point_in_the_gutter() {
        let (line, style) = hunk_header_line("@@ -1,4 +1,4 @@", true, true, 2, &theme());
        assert_eq!(style, Style::default().bg(theme().hunk_header_highlight_bg));
        assert!(spans_text(&line.spans).starts_with('>'));
        assert!(line.spans[0].style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn status_words_are_padded_to_eleven_columns_like_magit() {
        for kind in [
            ChangeKind::Added,
            ChangeKind::Copied,
            ChangeKind::Modified,
            ChangeKind::Deleted,
            ChangeKind::Renamed,
        ] {
            assert_eq!(change_kind_word(kind).len(), 11, "{kind:?}");
        }
    }

    #[test]
    fn copied_files_are_worded_as_new_file_same_as_added() {
        assert_eq!(
            change_kind_word(ChangeKind::Copied),
            change_kind_word(ChangeKind::Added)
        );
    }

    #[test]
    fn a_conflict_always_uses_the_word_unmerged_with_the_reason_as_a_trailing_suffix() {
        for reason in [
            ConflictReason::BothDeleted,
            ConflictReason::AddedByUs,
            ConflictReason::DeletedByThem,
            ConflictReason::AddedByThem,
            ConflictReason::DeletedByUs,
            ConflictReason::BothAdded,
            ConflictReason::BothModified,
        ] {
            assert_eq!(
                change_kind_word(ChangeKind::Conflict(reason)),
                "unmerged   "
            );
        }
        assert_eq!(
            change_kind_suffix(ChangeKind::Conflict(ConflictReason::BothDeleted)),
            " (both deleted)"
        );
        // Both-modified is Magit's plain two-way conflict - no parenthetical.
        assert_eq!(
            change_kind_suffix(ChangeKind::Conflict(ConflictReason::BothModified)),
            ""
        );
    }

    /// The refs buffer's rows, line for line against a real Doom Magit's
    /// own (`emacs --batch -f wagit-dump-refs` over a scratch repository
    /// with three local branches, a remote and two tags):
    ///
    /// ```text
    /// Branches (3)
    ///   feature/widgets1> origin/feature/widgets widgets again, unpushed
    /// @ main1>            origin/main third commit on main
    ///   stale             a stale branch commit
    /// ```
    ///
    /// Driven through the real `build_refs_nodes`, because the padding is
    /// computed *there* - a test that hand-built a `Row::Ref` with a `pad`
    /// literal would leave the column arithmetic untested, exactly as
    /// `a_fork_line_indents_its_lanes_under_the_commit_rows` once did.
    #[test]
    fn a_local_branch_row_matches_magits_own_columns() {
        use wagit_app::outline::FoldState;
        use wagit_app::refs_buffer::build_refs_nodes;
        use wagit_domain::types::{LocalRef, RefListing};

        let local = |name: &str, ahead: u32, upstream: Option<&str>, summary: &str| LocalRef {
            name: Some(name.into()),
            is_head: name == "main",
            upstream: upstream.map(str::to_string),
            upstream_gone: false,
            ahead,
            behind: 0,
            summary: summary.into(),
            tip: "0123456789ab".into(),
            focus_count: None,
        };
        let listing = RefListing {
            locals: vec![
                local(
                    "feature/widgets",
                    1,
                    Some("origin/feature/widgets"),
                    "widgets again, unpushed",
                ),
                local("main", 1, Some("origin/main"), "third commit on main"),
                local("stale", 0, None, "a stale branch commit"),
            ],
            ..RefListing::default()
        };

        let nodes = build_refs_nodes(
            &listing,
            "HEAD",
            wagit_domain::types::RefCounts::Off,
            &std::collections::HashMap::new(),
            &FoldState::empty(),
        );
        let rendered: Vec<String> = crate::row::build_rows(&nodes, None, false)
            .iter()
            .filter(|row| matches!(row, Row::Ref { .. }))
            .map(|row| line_text(&row_line(row, &theme(), 0, false, 200, None).0))
            .collect();

        assert_eq!(
            rendered,
            vec![
                "  feature/widgets1> origin/feature/widgets widgets again, unpushed",
                "@ main1>            origin/main third commit on main",
                "  stale             a stale branch commit",
            ]
        );
    }

    /// Remote branches and tags line up under the width the local branches
    /// set - magit sizes the column once, buffer-locally, before either of
    /// those sections is inserted.
    ///
    /// ```text
    /// Remote origin (/tmp/…) (2)
    ///   feature/widgets   more widgets
    ///   main              second commit, a longer summary line here
    ///
    /// Tags (2)
    ///   v0.1.0            second commit, a longer summary line here
    ///   v0.2.0            annotated tag
    /// ```
    #[test]
    fn remote_and_tag_rows_use_the_column_the_local_branches_sized() {
        use wagit_app::outline::FoldState;
        use wagit_app::refs_buffer::build_refs_nodes;
        use wagit_domain::types::{LocalRef, RefListing, RemoteRef, RemoteRefs, TagRef};

        let listing = RefListing {
            locals: vec![LocalRef {
                name: Some("feature/widgets".into()),
                is_head: false,
                upstream: None,
                upstream_gone: false,
                ahead: 1,
                behind: 0,
                summary: "widgets again, unpushed".into(),
                tip: "0123456789ab".into(),
                focus_count: None,
            }],
            remotes: vec![RemoteRefs {
                name: "origin".into(),
                url: "/tmp/remote".into(),
                branches: vec![
                    RemoteRef {
                        name: "feature/widgets".into(),
                        is_head: false,
                        summary: "more widgets".into(),
                        tip: "0123456789ab".into(),
                        focus_count: None,
                    },
                    RemoteRef {
                        name: "main".into(),
                        is_head: true,
                        summary: "second commit, a longer summary line here".into(),
                        tip: "0123456789ab".into(),
                        focus_count: None,
                    },
                ],
            }],
            tags: vec![
                TagRef {
                    name: "v0.1.0".into(),
                    message: "second commit, a longer summary line here".into(),
                    tip: "0123456789ab".into(),
                    focus_count: None,
                },
                TagRef {
                    name: "v0.2.0".into(),
                    message: "annotated tag".into(),
                    tip: "0123456789ab".into(),
                    focus_count: None,
                },
            ],
        };

        let nodes = build_refs_nodes(
            &listing,
            "HEAD",
            wagit_domain::types::RefCounts::Off,
            &std::collections::HashMap::new(),
            &FoldState::empty(),
        );
        let rendered: Vec<String> = crate::row::build_rows(&nodes, None, false)
            .iter()
            .filter(|row| matches!(row, Row::Ref { .. }))
            .map(|row| line_text(&row_line(row, &theme(), 0, false, 200, None).0))
            .collect();

        assert_eq!(
            &rendered[1..],
            [
                "  feature/widgets   more widgets",
                "  main              second commit, a longer summary line here",
                "  v0.1.0            second commit, a longer summary line here",
                "  v0.2.0            annotated tag",
            ]
        );
    }

    /// The focus column with counts on, against a real Doom Magit's own
    /// (`wagit-dump-refs <repo> HEAD all` over the same scratch
    /// repository, plus an `alias` branch pointing at `main`):
    ///
    /// ```text
    ///     = alias             third commit on main
    ///    <3 feature/widgets1> origin/feature/widgets widgets again, unpushed
    /// @     main1>            origin/main third commit on main
    ///    <1 stale             a stale branch commit
    /// ```
    ///
    /// Three things this pins that are easy to get wrong: the column is
    /// `%5s ` (six columns, right-aligned then a space), the marker is
    /// padded out *left*-aligned inside it, and a ref ahead of the focus
    /// reads `<N` while one behind reads `N>` - the opposite convention
    /// from the upstream marks two columns to the right.
    #[test]
    fn the_focus_column_matches_magits_own_when_counts_are_on() {
        use wagit_app::outline::FoldState;
        use wagit_app::refs_buffer::build_refs_nodes;
        use wagit_domain::types::{LocalRef, RefCounts, RefListing};

        let local = |name: &str,
                     is_head: bool,
                     ahead: u32,
                     upstream: Option<&str>,
                     summary: &str,
                     focus: (u32, u32)| LocalRef {
            name: Some(name.into()),
            is_head,
            upstream: upstream.map(str::to_string),
            upstream_gone: false,
            ahead,
            behind: 0,
            summary: summary.into(),
            tip: "0123456789ab".into(),
            focus_count: Some(focus),
        };
        let listing = RefListing {
            locals: vec![
                local("alias", false, 0, None, "third commit on main", (0, 0)),
                local(
                    "feature/widgets",
                    false,
                    1,
                    Some("origin/feature/widgets"),
                    "widgets again, unpushed",
                    (3, 1),
                ),
                local(
                    "main",
                    true,
                    1,
                    Some("origin/main"),
                    "third commit on main",
                    (0, 0),
                ),
                local("stale", false, 0, None, "a stale branch commit", (1, 1)),
            ],
            ..RefListing::default()
        };

        let nodes = build_refs_nodes(
            &listing,
            "HEAD",
            RefCounts::Branches,
            &std::collections::HashMap::new(),
            &FoldState::empty(),
        );
        let rendered: Vec<String> = crate::row::build_rows(&nodes, None, false)
            .iter()
            .filter(|row| matches!(row, Row::Ref { .. }))
            .map(|row| line_text(&row_line(row, &theme(), 0, false, 200, None).0))
            .collect();

        assert_eq!(
            rendered,
            vec![
                "    = alias             third commit on main",
                "   <3 feature/widgets1> origin/feature/widgets widgets again, unpushed",
                "@     main1>            origin/main third commit on main",
                "   <1 stale             a stale branch commit",
            ]
        );
    }

    /// A named focus is magit's `*`; only `HEAD` gets `@`. The glyph is
    /// how a `y c` buffer says it is comparing against a branch rather
    /// than against wherever HEAD happens to be.
    #[test]
    fn a_named_focus_is_starred_and_head_is_at_signed() {
        use wagit_app::outline::FoldState;
        use wagit_app::refs_buffer::build_refs_nodes;
        use wagit_domain::types::{LocalRef, RefCounts, RefListing};

        let listing = RefListing {
            locals: vec![LocalRef {
                name: Some("main".into()),
                is_head: true,
                upstream: None,
                upstream_gone: false,
                ahead: 0,
                behind: 0,
                summary: "a commit".into(),
                tip: "0123456789ab".into(),
                focus_count: None,
            }],
            ..RefListing::default()
        };
        let render = |focus: &str| {
            let nodes = build_refs_nodes(
                &listing,
                focus,
                RefCounts::Off,
                &std::collections::HashMap::new(),
                &FoldState::empty(),
            );
            crate::row::build_rows(&nodes, None, false)
                .iter()
                .filter(|row| matches!(row, Row::Ref { .. }))
                .map(|row| line_text(&row_line(row, &theme(), 0, false, 200, None).0))
                .collect::<Vec<_>>()
        };

        assert_eq!(render("HEAD"), vec!["@ main            a commit"]);
        assert_eq!(render("main"), vec!["* main            a commit"]);
    }

    /// A ref's cherry commits, and the indent magit gives them.
    ///
    /// `magit-log-wash-rev`'s cherry branch inserts
    /// `(make-string (1- magit-refs-focus-column-width) ?\s)` **only** when
    /// the buffer shows commit counts, so the same block is flush left with
    /// counts off and indented four columns with them on. Both dumped:
    ///
    /// ```text
    /// counts off            counts on
    ///   feature/widgets…       <3 feature/widgets…
    /// + 63c7003 widgets…        + 63c7003 widgets…
    /// ```
    #[test]
    fn cherry_rows_indent_only_when_the_buffer_shows_counts() {
        use std::collections::HashMap;
        use wagit_app::outline::FoldState;
        use wagit_app::refs_buffer::build_refs_nodes;
        use wagit_domain::types::{CherryCommit, LocalRef, RefCounts, RefListing};

        let listing = RefListing {
            locals: vec![LocalRef {
                name: Some("topic".into()),
                is_head: false,
                upstream: None,
                upstream_gone: false,
                ahead: 0,
                behind: 0,
                summary: "a topic commit".into(),
                tip: "0123456789ab".into(),
                focus_count: Some((1, 0)),
            }],
            ..RefListing::default()
        };
        let cherries = HashMap::from([(
            "refs/heads/topic".to_string(),
            vec![CherryCommit {
                equivalent: false,
                sha: "63c7003".into(),
                summary: "a topic commit".into(),
                author: "Test".into(),
                date: 0,
            }],
        )]);
        let mut fold = FoldState::empty();
        fold.expanded_refs.insert("refs/heads/topic".to_string());

        let render = |counts| {
            let nodes = build_refs_nodes(&listing, "HEAD", counts, &cherries, &fold);
            crate::row::build_rows(&nodes, None, false)
                .iter()
                .filter(|row| matches!(row, Row::Cherry { .. }))
                .map(|row| line_text(&row_line(row, &theme(), 0, false, 200, None).0))
                .collect::<Vec<_>>()
        };

        assert_eq!(render(RefCounts::Off), vec!["+ 63c7003 a topic commit"]);
        assert_eq!(
            render(RefCounts::Branches),
            vec!["    + 63c7003 a topic commit"]
        );
    }

    /// A cherry row carries the margin its buffer configures.
    /// `magit-log-wash-rev` draws one for the `cherry` style too, and
    /// `magit-cherry-margin` is `(t age … t 18)` - shown, with the author -
    /// where `magit-refs-margin`'s INIT is nil. So the same row draws a
    /// margin in the cherry buffer and none in the refs buffer, and which
    /// it is arrives already resolved on the `View`.
    #[test]
    fn a_cherry_row_draws_a_margin_only_where_the_buffer_has_one() {
        let row = Row::Cherry {
            equivalent: false,
            sha: "63c7003".into(),
            summary: "a topic commit".into(),
            indent: 0,
            author: "developer".into(),
            date: 0,
        };
        let spec = MarginSpec {
            margin: wagit_view::Margin {
                style: wagit_view::MarginStyle::Age,
                details: true,
                author_width: 18,
            },
            total_width: 80,
            // Three days after the commit, so the age is spelled out.
            now: 60 * 60 * 24 * 3,
        };

        let with = line_text(&row_line(&row, &theme(), 0, false, 80, Some(spec)).0);
        assert!(with.starts_with("+ 63c7003 a topic commit"), "{with}");
        assert!(with.contains("developer"), "the author column: {with}");
        assert!(with.trim_end().ends_with("3 days"), "the age: {with}");

        let without = line_text(&row_line(&row, &theme(), 0, false, 80, None).0);
        assert_eq!(without, "+ 63c7003 a topic commit");
    }

    /// A repository with no commits gets magit's own line, and *only* it -
    /// dumped from a real Doom Magit against a commit-less repository,
    /// where the whole header block is that one string.
    #[test]
    fn an_unborn_branch_gets_magits_darkness_line() {
        let branch = Branch {
            unborn: true,
            ..branch()
        };

        let lines = header_lines(&branch, &theme());

        assert_eq!(lines.len(), 1);
        assert_eq!(line_text(&lines[0]), "In the beginning there was darkness");
        // And unfaced, which was checked against a real magit's text
        // properties rather than chosen: the line comes back
        // `font-lock-face=nil` where the same probe reports
        // `magit-branch-local` for a `Head:` line's branch name. A first
        // cut coloured it like a ref.
        assert!(
            lines[0].spans.iter().all(|span| span.style.fg.is_none()),
            "magit gives this line no face at all"
        );
    }

    /// And it *replaces* the block rather than heading it:
    /// `magit-insert-status-headers` is an `if`, so no `Merge:`/`Push:`/
    /// `Tag:` row can survive beside it. All three are reachable before
    /// the first commit - they come from config and refs, not from HEAD -
    /// so "unborn implies nothing else to show" would be a wrong reason
    /// to get this right.
    #[test]
    fn an_unborn_branch_draws_no_other_header_line() {
        let branch = Branch {
            unborn: true,
            upstream: Some("origin/main".into()),
            upstream_summary: Some("a commit on the remote".into()),
            push_remote: Some("origin/main".into()),
            push_summary: Some("a commit on the remote".into()),
            tag: Some("v1".into()),
            ..branch()
        };

        let lines = header_lines(&branch, &theme());

        assert_eq!(
            lines.len(),
            1,
            "got: {:?}",
            lines.iter().map(line_text).collect::<Vec<_>>()
        );
    }

    /// `\ No newline at end of file` is a row of the hunk, drawn as git
    /// writes it: `\` in the sign column where a context line draws a
    /// space, and no number on either side, because the marker occupies
    /// no line of either file. Magit washes it as hunk body
    /// (`magit-diff-wash-hunk`'s loop accepts `-`, `+`, space **and**
    /// `\`) and `magit-section-paint` falls through to the context face
    /// for it.
    ///
    /// Driven through the real `build_nodes`, so the row's kind and text
    /// come from `DiffLine::NoNewline` itself rather than from a
    /// hand-built node that could agree with the renderer while the
    /// builder disagreed with both.
    #[test]
    fn a_no_newline_marker_renders_the_way_git_writes_it() {
        use wagit_app::outline::{FoldState, build_nodes};
        use wagit_domain::types::{DiffLine, EntryMode, FileEntry, Hunk, RepoSnapshot};

        let snapshot = RepoSnapshot {
            branch: branch(),
            merging: None,
            untracked: Vec::new(),
            unstaged: vec![FileEntry {
                path: "f.txt".into(),
                mode: EntryMode::Regular,
                old_path: None,
                kind: ChangeKind::Modified,
                hunks: vec![Hunk {
                    old_start: 1,
                    old_count: 1,
                    new_start: 1,
                    new_count: 1,
                    lines: vec![
                        DiffLine::Del {
                            text: "c".into(),
                            old_lineno: 1,
                        },
                        DiffLine::NoNewline,
                        DiffLine::Add {
                            text: "CHANGED".into(),
                            new_lineno: 1,
                        },
                        DiffLine::NoNewline,
                    ],
                }],
            }],
            staged: Vec::new(),
            recent_commits: Vec::new(),
            stashes: Vec::new(),
            recent_commits_heading: "Recent commits".into(),
            unpushed_to_push_remote: Vec::new(),
            unpulled_from_push_remote: Vec::new(),
            unpulled_from_upstream: Vec::new(),
        };

        let nodes = build_nodes(&snapshot, &FoldState::seeded_for(&snapshot));
        let rendered: Vec<String> = crate::row::build_rows(&nodes, None, false)
            .iter()
            .filter(|row| matches!(row, Row::DiffLine { .. }))
            .map(|row| line_text(&row_line(row, &theme(), 1, false, 200, None).0))
            .collect();

        assert_eq!(
            rendered,
            vec![
                " 1   -c",
                "     \\ No newline at end of file",
                "   1 +CHANGED",
                "     \\ No newline at end of file",
            ]
        );
    }
}
