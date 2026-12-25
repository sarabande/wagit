//! Pure rendering: turns `Row`/`Theme`/`Modal` grouped-view data into
//! styled ratatui `Line`/`ListItem`s. Nothing here owns state or talks to
//! `GitService` - `render.rs` calls into this module and decides *when* to
//! redraw, not *how* a given row/theme pair looks.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::row::Row;
use crate::theme::Theme;
use wagit_view::ModalView;
use wagit_view::node::{LineKind, RefFocus, RefKind, SectionKind};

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
/// exists, each label left-padded to width 10. The `Tag:` line is
/// sometimes `Tags:` - see `tags_header`, which is `magit-insert-tags-
/// header` and picks the label from how many tags there are.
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
    if let Some(line) = tags_header(branch, theme) {
        lines.push(line);
    }
    lines
}

/// `magit-insert-tags-header` (magit-status.el:681) - the closest tag
/// behind `HEAD`, the closest one ahead, or both.
///
/// ```elisp
/// (insert (format "%-10s" (if both-tags "Tags: " "Tag: ")))
/// (when this-tag  (insert-count this-tag this-cnt 'magit-branch-local))
/// (when both-tags (insert ", "))
/// (when next-tag  (insert-count next-tag next-cnt 'magit-tag))
/// ```
///
/// Three things here were dumped from a real Doom status buffer rather
/// than reasoned about. **The label changes with the count of tags**, not
/// with which one is present: `Tags:` only when both are. **A zero
/// distance prints no count at all** - magit's `(and (> count 0) ...)` -
/// so standing on the tag reads `Tag:      v1`. And **the whole line is
/// omitted** when neither exists, which is the header's general rule.
///
/// The two counts wear *different* faces, which is easy to miss in the
/// `cl-flet`: the current tag's count is `magit-branch-local`
/// ([`Theme::head_branch`], not [`Theme::branch_current`]) and the next
/// tag's is `magit-tag`, the same face as both names.
fn tags_header(branch: &wagit_domain::types::Branch, theme: &Theme) -> Option<Line<'static>> {
    let (this, next) = (branch.tag.as_ref(), branch.next_tag.as_ref());
    if this.is_none() && next.is_none() {
        return None;
    }
    let label = if this.is_some() && next.is_some() {
        "Tags:"
    } else {
        "Tag:"
    };
    let mut spans = vec![Span::raw(format!("{label:<10}"))];
    if let Some(tag) = this {
        push_tag_count(&mut spans, tag, theme.tag, theme.head_branch);
    }
    if this.is_some() && next.is_some() {
        spans.push(Span::raw(", "));
    }
    if let Some(tag) = next {
        push_tag_count(&mut spans, tag, theme.tag, theme.tag);
    }
    Some(Line::from(spans))
}

/// magit's `insert-count`: the tag's name, then its count in parentheses
/// and only when non-zero.
///
/// The two colours are separate parameters because the caller's two uses
/// disagree on the second one - `magit-branch-local` for the current
/// tag's count, `magit-tag` for the next tag's - while the name is
/// `magit-tag` in both.
fn push_tag_count(
    spans: &mut Vec<Span<'static>>,
    tag: &wagit_domain::types::TagDistance,
    name_colour: ratatui::style::Color,
    count_colour: ratatui::style::Color,
) {
    spans.push(Span::styled(
        tag.tag.clone(),
        Style::default().fg(name_colour),
    ));
    if tag.commits_since > 0 {
        spans.push(Span::raw(" ("));
        spans.push(Span::styled(
            tag.commits_since.to_string(),
            Style::default().fg(count_colour),
        ));
        spans.push(Span::raw(")"));
    }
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
/// Reserves the margin's columns against the row's text so far - the
/// truncate-or-pad half every margin row needs regardless of whether it
/// then draws real text into the reservation.
///
/// Display columns, not characters - a commit summary is real
/// user-authored text and can hold CJK or emoji, and a char count
/// undercounts those, letting the truncate-or-pad decision below think
/// there's more room left than the row actually has on screen.
fn reserve_margin(spans: &mut Vec<Span<'static>>, spec: MarginSpec) {
    let used: usize = spans.iter().map(|s| s.content.width()).sum();
    let text_width = spec
        .total_width
        .saturating_sub(crate::margin::width(spec.margin));
    if used > text_width {
        truncate_spans(spans, text_width);
    } else {
        spans.push(Span::raw(" ".repeat(text_width - used)));
    }
}

fn append_margin(
    spans: &mut Vec<Span<'static>>,
    margin: Option<MarginSpec>,
    author: &str,
    date: i64,
    shortstat: Option<Option<wagit_domain::types::ShortStat>>,
    theme: &Theme,
) {
    let Some(spec) = margin else { return };
    reserve_margin(spans, spec);
    // The margin is several spans only under the shortstat style, whose
    // two counts magit faces with `magit-diffstat-added`/`-removed` - the
    // same pair a diffstat row's `+`/`-` marks already take here. Every
    // other style comes back as a single `Plain` run, which is what it
    // has always been.
    for segment in crate::margin::render(
        spec.margin,
        author,
        date,
        spec.now,
        spec.utc_offset_seconds,
        shortstat,
    ) {
        let colour = match segment.face {
            crate::margin::Face::Plain => theme.disabled,
            crate::margin::Face::Added => theme.diffstat_add,
            crate::margin::Face::Removed => theme.diffstat_del,
        };
        spans.push(Span::styled(segment.text, Style::default().fg(colour)));
    }
}

/// A ref row whose margin has not been read - `commit_margin`'s own
/// failure case, or (in practice, always) the margin being off, in which
/// case `margin` is `None` here too and nothing is reserved at all. Real
/// Magit's own fallback is a bare `(magit-make-margin-overlay)` - a
/// single space, which the window margin already pads out to full width
/// on its own - so the columns are reserved and left blank rather than
/// showing stale or invented text (#167).
fn append_blank_margin(spans: &mut Vec<Span<'static>>, margin: Option<MarginSpec>) {
    let Some(spec) = margin else { return };
    reserve_margin(spans, spec);
    // The window margin itself is always `margin::width` columns wide in
    // Emacs, filled with the overlay's own string padded by the display
    // engine - here that means the row's total width must still reach
    // `total_width` even though nothing is drawn into it.
    spans.push(Span::raw(" ".repeat(crate::margin::width(spec.margin))));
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

/// `refined_spans` with token colours laid over it (#179). The text is cut
/// at every refinement and token boundary; each piece keeps the line's wash
/// (or the refinement band) and takes the token's colour as foreground.
fn syntax_spans(
    text: &str,
    refine: &[(usize, usize)],
    syntax: &[crate::syntax::Span],
    face: &DiffFace,
    base: Style,
) -> Vec<Span<'static>> {
    let mut cuts: Vec<usize> = std::iter::once(0)
        .chain(refine.iter().flat_map(|&(a, b)| [a, b]))
        .chain(syntax.iter().flat_map(|&(a, b, _)| [a, b]))
        .chain(std::iter::once(text.len()))
        .filter(|&c| c <= text.len() && text.is_char_boundary(c))
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let refined = Style::default().bg(face.refine_bg);
    cuts.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let in_refine = refine.iter().any(|&(s, e)| s <= a && b <= e);
            let style = if in_refine {
                refined.fg(face.refine_fg)
            } else {
                base
            };
            let style = match syntax.iter().find(|&&(s, e, _)| s <= a && b <= e) {
                Some(&(_, _, colour)) => style.fg(colour),
                None => style,
            };
            Span::styled(text[a..b].to_string(), style)
        })
        .collect()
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
    syntax: &[crate::syntax::Span],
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
    if syntax.is_empty() {
        spans.extend(refined_spans(text, refine, &face, base));
    } else {
        spans.extend(syntax_spans(text, refine, syntax, &face, base));
    }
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
/// **The fold marker sits in the gutter's leading columns, not ahead of
/// the row.** A hunk heading lines up with its own diff lines through that
/// gutter, so prefixing it the way a file row is prefixed would push the
/// `@@` out of alignment with the body it heads. The left of the gutter is
/// also where the indicator would be in Emacs - `v`/`>` are magit's *left
/// fringe* bitmaps - so this is the closer analogue as well as the tidier
/// one. A gutter too narrow to hold it draws none rather than shifting the
/// row.
fn hunk_header_line(
    header: &str,
    highlighted: bool,
    is_cursor: bool,
    gutter: usize,
    expanded: bool,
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
    let width = gutter_indent(gutter) - 1;
    let indent = if width >= 2 {
        format!(
            "{}{}",
            if expanded { "v " } else { "> " },
            " ".repeat(width - 2)
        )
    } else {
        " ".repeat(width)
    };
    let line = Line::from(Span::styled(
        format!("{}{indent}{header}", cursor_cell(is_cursor)),
        style,
    ));
    (line, Style::default().bg(bg))
}

/// The hash's colour, which is the *only* thing `=S` changes -
/// `magit-log-wash-rev` pcases git's `%G?` verdict onto a
/// `magit-signature-*` face and paints the hash with it, and does nothing
/// else with the answer.
///
/// `N` (git saying there is no signature) and a log read without `=S` both
/// land on `magit-hash`. magit's own pcase folds them together too, its
/// `?N` and `_` arms both being `magit-hash` - which is right for the
/// colour and is why the *type* keeps them apart.
fn signature_colour(
    signature: Option<wagit_domain::types::SignatureStatus>,
    theme: &crate::theme::Theme,
) -> Color {
    use wagit_domain::types::SignatureStatus as S;
    match signature {
        None | Some(S::None) => theme.commit_sha,
        Some(S::Good) => theme.signature_good,
        Some(S::Bad) => theme.signature_bad,
        Some(S::Untrusted) => theme.signature_untrusted,
        Some(S::Expired) => theme.signature_expired,
        Some(S::ExpiredKey) => theme.signature_expired_key,
        Some(S::Revoked) => theme.signature_revoked,
        Some(S::Error) => theme.signature_error,
    }
}

/// The graph's spans: one per run sharing a colour.
///
/// Uncoloured art is a single span in `theme.log_graph`, which is what
/// every graph was before `-c` went live and what Doom's own
/// `magit-log-graph` face paints. With `--color` on, git's lane colours
/// are emitted as the **terminal's** ANSI colours rather than mapped into
/// the theme - which is what magit does too: `ansi-color` resolves them
/// against the terminal palette, so a lane is the user's red, not a red
/// wagit picked.
fn graph_spans<'a>(
    graph: &wagit_domain::types::GraphArt,
    theme: &crate::theme::Theme,
) -> Vec<Span<'a>> {
    graph
        .runs()
        .into_iter()
        .map(|(text, colour)| match colour {
            None => Span::styled(text, Style::default().fg(theme.log_graph)),
            Some(colour) => {
                let base = match colour.ansi {
                    31 => Color::Red,
                    32 => Color::Green,
                    33 => Color::Yellow,
                    34 => Color::Blue,
                    35 => Color::Magenta,
                    _ => Color::Cyan,
                };
                let style = Style::default().fg(base);
                Span::styled(
                    text,
                    match colour.bold {
                        true => style.add_modifier(Modifier::BOLD),
                        false => style,
                    },
                )
            }
        })
        .collect()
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
            title,
            kind,
            expanded,
        } => {
            let marker = if *expanded { "v" } else { ">" };
            // Every other section header uses the same bold
            // `section_header` colour regardless of `kind` - a
            // `(signature)` heading is the one exception, since real
            // Magit's `magit-diff-wash-signature` gives it `magit-
            // signature-good` for a verified signature and `(italic
            // bold)` for anything else (`Can't check signature`, or a
            // message neither of its two patterns recognised). `good` is
            // `wagit_git::signature::parse`'s own text match, carried on
            // the row rather than re-run here against `title` - a second
            // copy of that match belongs to exactly the bug class this
            // codebase keeps a name for (see `SignatureBlock::good`'s doc
            // comment).
            let style = match kind {
                SectionKind::Signature { good: true } => Style::default().fg(theme.signature_good),
                SectionKind::Signature { good: false } => {
                    Style::default().add_modifier(Modifier::ITALIC | Modifier::BOLD)
                }
                _ => Style::default()
                    .fg(theme.section_header)
                    .add_modifier(Modifier::BOLD),
            };
            let line = Line::from(Span::styled(format!("{marker} {title}"), style));
            (line, cursor_style(is_cursor, theme))
        }
        Row::File {
            path,
            kind,
            old_path,
            merge_status,
            expanded,
        } => {
            // The merge-preview buffer's own words, which magit builds
            // from merge-tree's status line rather than from a change
            // kind - `changed` where an ordinary diff says `modified`.
            let (word, suffix) = match merge_status {
                Some(status) => (
                    format!("{:<11}", status.word()),
                    status
                        .long()
                        .map_or(String::new(), |long| format!(" ({long})")),
                ),
                None => (
                    change_kind_word(*kind).to_string(),
                    change_kind_suffix(*kind).to_string(),
                ),
            };
            let target = match old_path {
                Some(old) => format!("{old} -> {path}"),
                None => path.clone(),
            };
            // magit-diff-file-heading is bold in the ordinary foreground
            // rather than a colour of its own.
            // The same `v`/`>` a section heading wears, and nothing at
            // all for a file with no hunks - see `Row::File::expanded`.
            let marker = match expanded {
                Some(true) => "v ",
                Some(false) => "> ",
                None => "",
            };
            let line = Line::from(Span::styled(
                format!("{marker}{word}{target}{suffix}"),
                Style::default()
                    .fg(theme.file_heading)
                    .add_modifier(Modifier::BOLD),
            ));
            (line, cursor_style(is_cursor, theme))
        }
        Row::Hunk {
            header,
            highlighted,
            expanded,
            ..
        } => hunk_header_line(header, *highlighted, is_cursor, gutter, *expanded, theme),
        Row::DiffLine {
            kind,
            text,
            old_lineno,
            new_lineno,
            refine,
            syntax,
            highlighted,
        } => {
            let spans = diff_line_spans(
                *kind,
                text,
                *old_lineno,
                *new_lineno,
                refine,
                syntax,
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
            let mut spans = vec![Span::raw(" ".repeat(*pad))];
            spans.extend(graph_spans(graph, theme));
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
        // `++header`'s text is drawn **unstyled**, which is magit's own
        // answer rather than a default fallen back on: a face probe over a
        // real `++header` log buffer reports no `font-lock-face` on any
        // character of these lines, unlike the heading above them, where
        // the hash and the refnames both carry one.
        Row::HeaderLine { graph, text, pad } => {
            let mut spans = vec![Span::raw(" ".repeat(*pad))];
            spans.extend(graph_spans(graph, theme));
            spans.push(Span::raw(text.clone()));
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
        Row::Commit {
            sha,
            signature,
            summary,
            decoration,
            author,
            date,
            shortstat,
            graph,
        } => {
            // Magit's own order, from `magit-log-wash-rev`: hash, a space,
            // then the graph, then the refs, then the summary. The hash
            // comes *first* because `align` is true whenever `--stat` is
            // off, which it is here - git's raw output has the graph first
            // and magit swaps them.
            let mut spans = vec![
                Span::styled(
                    sha.clone(),
                    Style::default().fg(signature_colour(*signature, theme)),
                ),
                Span::raw(" "),
            ];
            if !graph.is_empty() {
                // Verbatim, trailing spaces included: git reserves `2n-1`
                // columns for n lanes, so this is deliberately ragged and
                // padding it to a common width would be the bug.
                spans.extend(graph_spans(graph, theme));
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
            append_margin(&mut spans, margin, author, *date, *shortstat, theme);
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
                let scaled = (total * bar_budget * 2 + *widest) / ((*widest).max(1) * 2);
                // A file with a real addition *and* a real removal needs
                // room for both marks - git's own diffstat bumps such a
                // file's total to 2 rather than letting the smaller side
                // round away to nothing (verified against a real `git diff
                // --stat`: a 1-add/1-del file beside an 800-change one
                // prints `2 +-`, never a bare `1 +`).
                if *added > 0 && *removed > 0 {
                    scaled.max(2)
                } else {
                    scaled.max(1)
                }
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
                Span::raw(format!(
                    "{} ",
                    crate::grid::pad_display_width(&fit_path(path, path_width), path_width)
                )),
                Span::raw(format!("| {total:>4} ")),
            ];
            // `magit-diffstat-added`/`-removed`, not the `magit-diff-*`
            // pair - doom-themes-base darkens the latter by 0.2 and
            // leaves these at `vc-added`/`vc-deleted`. Resolved through
            // the darkened pair here until the shortstat margin (`L x`)
            // needed the same two faces and they were read from the
            // theme source.
            spans.push(Span::styled(
                "+".repeat(plus),
                Style::default().fg(theme.diffstat_add),
            ));
            spans.push(Span::styled(
                "-".repeat(minus),
                Style::default().fg(theme.diffstat_del),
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
        // `magit-log-wash-rev`'s reflog columns, dumped from a real buffer:
        // the abbreviated hash, the row's number in two columns, then the
        // action padded to sixteen - `magit-reflog-format-subject`'s own
        // `(format "%-16s ")` - and the message.
        Row::Reflog {
            sha,
            index,
            action,
            summary,
            author,
            date,
        } => {
            let mut spans = vec![
                Span::styled(format!("{sha} "), Style::default().fg(theme.commit_sha)),
                Span::raw(format!("{index:<2} ")),
                Span::styled(
                    format!("{action:<16} "),
                    Style::default().fg(theme.upstream),
                ),
                Span::raw(summary.clone()),
            ];
            append_margin(&mut spans, margin, author, *date, None, theme);
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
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
            append_margin(&mut spans, margin, author, *date, None, theme);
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
            margin: ref_margin,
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
            // `magit-refs--maybe-format-margin`: a real committer/date
            // when the read succeeded, else magit's own bare-overlay
            // fallback - reserved columns, no text (#167).
            match ref_margin {
                Some((author, date)) => {
                    append_margin(&mut spans, margin, author, *date, None, theme)
                }
                None => append_blank_margin(&mut spans, margin),
            }
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
        // The selector where a commit row puts its hash - magit propertizes
        // it with `magit-hash` in `magit-log-wash-rev`, which is the same
        // face a log row's hash wears, and then the message unsplit.
        Row::Stash {
            index,
            message,
            author,
            date,
        } => {
            let mut spans = vec![
                Span::styled(
                    format!("stash@{{{index}}} "),
                    Style::default().fg(theme.commit_sha),
                ),
                Span::raw(message.clone()),
            ];
            append_margin(&mut spans, margin, author, *date, None, theme);
            (Line::from(spans), cursor_style(is_cursor, theme))
        }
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
        // magit's `magit-submodule-list-columns` order is Path(25)
        // Version(25) Branch(20), and no face on Path itself (Version and
        // Branch do get faces there - bold/dirty/shadow, main-branch
        // shadow - which this buffer's plain-text rows don't reproduce,
        // the same call the refs buffer's own un-faced columns already
        // make in places). A blank cell still occupies its column width,
        // as magit's own blank ahead/behind cells do.
        Row::Submodule {
            path,
            branch,
            version,
            unpulled_from_push_remote,
            unpulled_from_upstream,
            unpushed_to_push_remote,
            unpushed_to_upstream,
            stash_count,
            branch_count,
        } => {
            // `magit-repolist-insert-count`'s blank-vs-`0` rule: an
            // unresolved reference (no upstream/push-remote configured)
            // is blank, not zero - `Option::None` carries that, `u32`
            // alone can't.
            let count = |n: &Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
            (
                Line::from(format!(
                    "{path:<25}{:<25}{:<20}{:>3}{:>3}{:>3}{:>3}{stash_count:>3}{branch_count:>3}",
                    version.as_deref().unwrap_or_default(),
                    branch.as_deref().unwrap_or_default(),
                    count(unpulled_from_push_remote),
                    count(unpulled_from_upstream),
                    count(unpushed_to_push_remote),
                    count(unpushed_to_upstream),
                )),
                cursor_style(is_cursor, theme),
            )
        }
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
        // `hscroll` is in *display* columns (it comes from `Line::width()`,
        // which is unicode-width-aware), so the cut has to be measured the
        // same way - a character count would over-scroll on anything wider
        // than one column (CJK, most emoji) and could consume the whole
        // span while still owing width, silently dropping the tail this
        // pan exists to reveal.
        let width = span.content.width();
        if width <= remaining {
            remaining -= width;
            continue;
        }
        let mut consumed = 0usize;
        let text: String = span
            .content
            .chars()
            .skip_while(|c| {
                if consumed >= remaining {
                    return false;
                }
                consumed += UnicodeWidthChar::width(*c).unwrap_or(0);
                true
            })
            .collect();
        kept.push(Span::styled(text, span.style));
        remaining = 0;
    }
    Line::from(kept)
}

/// Emacs' mode-line `%p`: "print percent of buffer above top of window, or
/// Top, Bot or All" (`C-h v mode-line-format`, checked live rather than
/// recalled) - the one piece of ordinary Emacs chrome every `magit-mode`
/// buffer shows and wagit never has, having no mode line (#154).
///
/// **The shape, not Emacs' own algorithm** - the file this sits beside
/// makes the same call for horizontal scroll, and for the same reason:
/// Emacs measures raw buffer character positions, including whatever is
/// folded away under an invisible overlay, where wagit's rows are a flat
/// list a folded section's children are simply absent from. `total_rows`
/// is `rows.len()` *after* folding, so "percent of the buffer" becomes
/// "percent of what's currently navigable" - the honest analogue given
/// wagit's own fold model, not a deviation from it.
///
/// `total_rows == 0` and "the whole buffer fits" are both `All`, matching
/// `%p`'s own third case rather than inventing a fourth answer for an
/// empty buffer.
pub(crate) fn scroll_position(offset: usize, total_rows: usize, viewport_height: usize) -> String {
    if total_rows == 0 || total_rows <= viewport_height {
        return "All".to_string();
    }
    if offset == 0 {
        return "Top".to_string();
    }
    if offset + viewport_height >= total_rows {
        return "Bot".to_string();
    }
    format!("{}%", (offset * 100) / total_rows)
}

/// Turns a `modal_view::grouped()` view into styled `Line`s: title, then
/// switches (checkbox + label) if any, then the column grid from
/// `grid::layout_groups`. Group header cells (from `layout_groups`'
/// `is_group_header` flag) are bold; everything else plain.
/// A path cut to `width` columns from the *left*, the way `git diff --stat`
/// elides one: `.../crates/wagit-render/src/view.rs`. The tail is
/// what identifies a file, so the head is what goes.
fn fit_path(path: &str, width: usize) -> String {
    // `width` is a display-column budget, so both the decision to truncate
    // and the amount kept have to be measured that way - a char count
    // undercounts a path holding CJK or emoji, letting one through wider
    // than the column it is meant to fit and leaving `pad_display_width` to
    // overshoot downstream.
    if path.width() <= width {
        return path.to_string();
    }
    let keep = width.saturating_sub(3);
    let chars: Vec<char> = path.chars().collect();
    let mut tail_width = 0usize;
    let mut start = chars.len();
    for (i, c) in chars.iter().enumerate().rev() {
        let w = UnicodeWidthChar::width(*c).unwrap_or(0);
        if tail_width + w > keep {
            break;
        }
        tail_width += w;
        start = i;
    }
    let tail: String = chars[start..].iter().collect();
    format!("...{tail}")
}

/// Everything a commit row needs to place its margin: the margin's own
/// shape (from the session, since which buffer is showing decides it), how
/// wide the row is, and the instant to measure ages against.
///
/// `now` and `utc_offset_seconds` are passed in rather than read per row so
/// that every row in a frame agrees, and so `margin::render` stays pure.
#[derive(Clone, Copy)]
pub(crate) struct MarginSpec {
    pub margin: wagit_view::Margin,
    pub total_width: usize,
    pub now: i64,
    /// The viewer's current UTC offset, in seconds - only read under
    /// [`wagit_view::MarginStyle::Date`], see `margin::format_date`.
    pub utc_offset_seconds: i32,
}

/// Cuts a row's spans down to `width` columns, ellipsising the last one
/// that survives. Only a commit row needs this - it is the one row that has
/// to leave space for something drawn after it.
fn truncate_spans(spans: &mut Vec<Span<'static>>, width: usize) {
    // `width` is a display-column budget (see `append_margin`'s own `used`)
    // and has to be spent that way - a char count lets a span full of CJK
    // or emoji through untruncated while believing it fits.
    let ellipsis_width = UnicodeWidthChar::width('…').unwrap_or(1);
    let mut remaining = width;
    let mut kept: Vec<Span<'static>> = Vec::new();
    for span in spans.drain(..) {
        let w = span.content.width();
        if w <= remaining {
            remaining -= w;
            kept.push(span);
            continue;
        }
        if remaining >= ellipsis_width {
            let budget = remaining - ellipsis_width;
            let mut consumed = 0usize;
            let text: String = span
                .content
                .chars()
                .take_while(|c| {
                    let cw = UnicodeWidthChar::width(*c).unwrap_or(0);
                    if consumed + cw > budget {
                        false
                    } else {
                        consumed += cw;
                        true
                    }
                })
                .collect();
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
        let columns: Vec<crate::grid::BorrowedGroup<'_>> = groups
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

/// Rows to pin over the top of the list so a long diff keeps saying which
/// file (and hunk) the viewport is inside: the enclosing `File` row, then the
/// enclosing `Hunk` row if it has itself scrolled off. Empty when the top
/// row is already a heading, when nothing encloses it, or when pinning would
/// cover the selection - point must never be hidden by the overlay.
pub fn sticky_rows(rows: &[Row], offset: usize, selected: Option<usize>) -> Vec<usize> {
    let mut hunk = None;
    let mut file = None;
    for i in (0..=offset.min(rows.len().saturating_sub(1))).rev() {
        match rows.get(i) {
            Some(Row::DiffLine { .. }) => {}
            Some(Row::Hunk { .. }) => {
                if hunk.is_none() {
                    hunk = Some(i);
                }
            }
            Some(Row::File { .. }) => {
                file = Some(i);
                break;
            }
            _ => break,
        }
    }
    let Some(file) = file.filter(|&f| f < offset) else {
        return Vec::new();
    };
    let pinned: Vec<usize> = std::iter::once(file)
        .chain(hunk.filter(|&h| h < offset))
        .collect();
    let covered = offset..offset + pinned.len();
    if selected.is_some_and(|s| covered.contains(&s)) {
        return Vec::new();
    }
    pinned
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
            next_tag: None,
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

    fn tag(name: &str, commits_since: u32) -> wagit_domain::types::TagDistance {
        wagit_domain::types::TagDistance {
            tag: name.into(),
            commits_since,
        }
    }

    fn tag_line(this: Option<(&str, u32)>, next: Option<(&str, u32)>) -> Option<String> {
        let mut b = branch();
        b.head_summary = Some("initial commit".into());
        b.tag = this.map(|(n, c)| tag(n, c));
        b.next_tag = next.map(|(n, c)| tag(n, c));
        header_lines(&b, &crate::theme::default_theme())
            .iter()
            .map(line_text)
            .find(|line| line.starts_with("Tag"))
    }

    /// `magit-insert-tags-header`, dumped from a real Doom status buffer
    /// rather than reasoned about - all four shapes it can take.
    ///
    /// The label is `Tags:` only when **both** tags are present, not when
    /// the next one is; a zero distance prints no count at all; and with
    /// neither tag the line is absent rather than blank.
    #[test]
    fn the_tags_header_takes_magits_four_shapes() {
        assert_eq!(
            tag_line(Some(("v1", 0)), None).as_deref(),
            Some("Tag:      v1")
        );
        assert_eq!(
            tag_line(Some(("v1", 3)), None).as_deref(),
            Some("Tag:      v1 (3)")
        );
        assert_eq!(
            tag_line(Some(("v1", 1)), Some(("v2", 1))).as_deref(),
            Some("Tags:     v1 (1), v2 (1)")
        );
        assert_eq!(
            tag_line(None, Some(("v2", 2))).as_deref(),
            Some("Tag:      v2 (2)"),
            "one tag, so the singular label - even though it is the *next* one"
        );
        assert_eq!(tag_line(None, None), None, "omitted, not blank");
    }

    /// The two counts wear different faces, which the `cl-flet` makes easy
    /// to miss: the current tag's is `magit-branch-local` and the next
    /// tag's is `magit-tag`, the same face as both names.
    ///
    /// Asserted on **spans** rather than text, because the whole
    /// distinction is invisible in `line_text` - the shortstat margin
    /// records three face mutations surviving a text-only assertion.
    #[test]
    fn the_two_tag_counts_wear_different_faces() {
        let theme = crate::theme::default_theme();
        let mut b = branch();
        b.head_summary = Some("initial commit".into());
        b.tag = Some(tag("v1", 1));
        b.next_tag = Some(tag("v2", 2));
        let lines = header_lines(&b, &theme);
        let line = lines
            .iter()
            .find(|l| line_text(l).starts_with("Tag"))
            .expect("a tags line");

        let coloured: Vec<(String, ratatui::style::Color)> = line
            .spans
            .iter()
            .filter_map(|s| s.style.fg.map(|fg| (s.content.to_string(), fg)))
            .collect();
        assert_eq!(
            coloured,
            vec![
                ("v1".to_string(), theme.tag),
                ("1".to_string(), theme.head_branch),
                ("v2".to_string(), theme.tag),
                ("2".to_string(), theme.tag),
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
            signature: None,
            sha: "a4f06f2e51be".into(),
            summary: "Merge side".into(),
            decoration: None,
            author: "developer".into(),
            date: 0,
            shortstat: None,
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
            signature: None,
            sha: "a4f06f2e51be".into(),
            summary: "Merge side".into(),
            decoration: None,
            author: "developer".into(),
            date: 0,
            shortstat: None,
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

    /// `git diff --stat` scales a small file's bar against the block's
    /// widest change, but never lets that scaling erase one side of a real
    /// two-sided change - a file with a genuine addition *and* a genuine
    /// removal keeps both marks even when it is dwarfed by its neighbour.
    /// Verified against a real repository: `git diff --stat` on a 1-add/
    /// 1-del file beside an 800-change file prints `2 +-`, never a bare
    /// `1 +`. `Row::DiffStatFile::widest` is the same denominator that
    /// already keeps a lone-sided small file from rounding away to zero
    /// marks (see the sibling test below) - this is its two-sided twin.
    #[test]
    fn a_small_two_sided_change_keeps_both_of_its_marks_beside_a_much_larger_file() {
        let row = Row::DiffStatFile {
            path: "small.txt".into(),
            added: 1,
            removed: 1,
            widest: 800,
        };

        let (line, _) = row_line(&row, &theme(), 0, false, 80, None);
        let text = line_text(&line);

        // Exact counts, not just presence - the bug this pins bumped the
        // whole file's mark total, and a mutant that bumps it for *every*
        // file (one-sided included) would still pass a bare `contains`
        // check on this test alone.
        assert_eq!(
            (text.matches('+').count(), text.matches('-').count()),
            (1, 1),
            "expected exactly one `+` and one `-` mark, got {text:?}"
        );
    }

    /// The sibling of the test above: a lone-sided small change (all
    /// additions, no removals) still gets its one mark rather than
    /// rounding away to nothing - `Row::DiffStatFile`'s own doc comment
    /// ("A file with any change at all keeps one mark") already promises
    /// this; pinned here so the two-sided fix above can't regress it, and
    /// pinned to an exact count so a fix that bumps *every* file's marks
    /// to two (not just two-sided ones) can't pass by accident.
    #[test]
    fn a_small_one_sided_change_still_gets_its_one_mark_beside_a_much_larger_file() {
        let row = Row::DiffStatFile {
            path: "small.txt".into(),
            added: 2,
            removed: 0,
            widest: 800,
        };

        let (line, _) = row_line(&row, &theme(), 0, false, 80, None);
        let text = line_text(&line);

        assert_eq!(
            (text.matches('+').count(), text.matches('-').count()),
            (1, 0),
            "expected exactly one `+` mark and no `-` mark, got {text:?}"
        );
    }

    /// The path column is padded to `path_width` so the `|` count column
    /// starts at the same place on every row - but `format!("{:<N}", ...)`
    /// pads on Rust's own `width` count, which is *characters*, not
    /// display columns (confirmed by hand: `format!("{:<10}", "中中中中中")`
    /// prints 5 wide characters, worth 10 display columns, plus 5 more
    /// space characters, for 15 total). A path holding CJK or emoji
    /// therefore overshoots `path_width` in real terminal columns while
    /// satisfying it in Rust's count, pushing the `|` right of where an
    /// ASCII path's row puts it.
    #[test]
    fn a_wide_character_path_still_lines_up_its_count_column_with_an_ascii_ones() {
        let ascii = Row::DiffStatFile {
            path: "small.txt".into(),
            added: 1,
            removed: 0,
            widest: 1,
        };
        let wide = Row::DiffStatFile {
            path: "文件.txt".into(),
            added: 1,
            removed: 0,
            widest: 1,
        };

        let (ascii_line, _) = row_line(&ascii, &theme(), 0, false, 80, None);
        let (wide_line, _) = row_line(&wide, &theme(), 0, false, 80, None);

        // Display *column*, not byte offset - `str::find` returns a byte
        // index, and a CJK character is 3 UTF-8 bytes but only 2 display
        // columns, so a byte-offset comparison would flag columns that are
        // genuinely aligned in a real terminal as misaligned.
        let bar_at = |text: &str| {
            let idx = text.find('|').expect("a count column");
            text[..idx].width()
        };
        assert_eq!(
            bar_at(&line_text(&ascii_line)),
            bar_at(&line_text(&wide_line)),
            "{:?} vs {:?}",
            line_text(&ascii_line),
            line_text(&wide_line)
        );
    }

    /// `fit_path`'s own truncation decision has to be measured in display
    /// columns too, separately from the padding fix above: a path made
    /// entirely of double-width characters can have a *char count* under
    /// `width` while its *display width* is well over it, so a char-count
    /// check lets it through untruncated - wider on screen than the column
    /// it is meant to occupy.
    #[test]
    fn a_path_of_wide_characters_truncates_on_display_width_not_char_count() {
        let path = "中".repeat(10); // 10 chars, 20 display columns
        let fitted = fit_path(&path, 15);

        assert_ne!(fitted, path, "a 20-column path was not truncated to 15");
        assert!(
            fitted.width() <= 15,
            "fitted path is {} columns wide, wider than the 15-column budget: {fitted:?}",
            fitted.width()
        );
        assert!(fitted.starts_with("..."), "{fitted:?}");
    }

    /// `SectionKind::Signature { good: true }` gets real Magit's
    /// `magit-signature-good` colour - the one section heading whose
    /// colour depends on `kind` at all. Every other kind (`DiffStat`
    /// included) still gets the plain bold `section_header` colour, which
    /// the second half of this test pins so a mutation collapsing the
    /// `match` to one arm can't pass by accident.
    #[test]
    fn a_good_signature_heading_gets_the_signature_good_colour() {
        let theme = theme();
        let good = Row::SectionHeader {
            title: "gpg: Good signature from \"Wagit Test <t@example.com>\" [ultimate]".into(),
            kind: SectionKind::Signature { good: true },
            expanded: false,
        };
        let (line, _) = row_line(&good, &theme, 0, false, 80, None);
        assert_eq!(line.spans[0].style.fg, Some(theme.signature_good));

        let diffstat = Row::SectionHeader {
            title: "1 file changed, 1 insertion(+)".into(),
            kind: SectionKind::DiffStat,
            expanded: false,
        };
        let (line, _) = row_line(&diffstat, &theme, 0, false, 80, None);
        assert_eq!(line.spans[0].style.fg, Some(theme.section_header));
    }

    /// `good: false` covers both "Can't check signature" and an
    /// unrecognised gpg message - real Magit gives both `(italic bold)`
    /// rather than one of its seven signature colours, so this asserts
    /// the modifiers rather than a colour that isn't there.
    #[test]
    fn a_not_good_signature_heading_is_italic_bold_with_no_signature_colour() {
        let theme = theme();
        let row = Row::SectionHeader {
            title: "gpg: Can't check signature: No public key".into(),
            kind: SectionKind::Signature { good: false },
            expanded: false,
        };
        let (line, _) = row_line(&row, &theme, 0, false, 80, None);
        let style = line.spans[0].style;
        assert_eq!(style.fg, None, "no signature colour for this case");
        assert!(style.add_modifier.contains(Modifier::ITALIC));
        assert!(style.add_modifier.contains(Modifier::BOLD));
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
            syntax: Vec::new(),
            highlighted: false,
        }
    }

    /// #179: a token's colour becomes the foreground of exactly its bytes,
    /// the line's own wash is kept, and an empty syntax list takes the old
    /// path (so the default look is untouched).
    #[test]
    fn syntax_colour_sets_the_token_foreground_and_keeps_the_wash() {
        let red = Color::Rgb(255, 0, 0);
        let spans = diff_line_spans(
            LineKind::Add,
            "let x",
            None,
            Some(1),
            &[],
            &[(0, 3, red)],
            false,
            false,
            2,
            &theme(),
        );
        let plain = diff_line_spans(
            LineKind::Add,
            "let x",
            None,
            Some(1),
            &[],
            &[],
            false,
            false,
            2,
            &theme(),
        );
        let find = |v: &[Span<'static>], t: &str| v.iter().find(|s| s.content == t).cloned();
        let kw = find(&spans, "let").expect("token span");
        assert_eq!(kw.style.fg, Some(red));
        let rest = find(&spans, " x").expect("rest span");
        assert_ne!(rest.style.fg, Some(red));
        assert_eq!(kw.style.bg, rest.style.bg, "wash kept");
        assert!(find(&plain, "let x").is_some(), "control: one plain span");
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
            &[],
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
        let (line, style) = hunk_header_line("@@ -1,4 +1,4 @@", false, false, 2, true, &theme());
        // The fold marker takes the gutter's first two columns, so the
        // header still starts where it did - which is the alignment this
        // test is about.
        assert_eq!(spans_text(&line.spans), " v     @@ -1,4 +1,4 @@");
        assert_eq!(style, Style::default().bg(theme().hunk_header_bg));

        // which is exactly where a diff line at the same gutter width puts
        // its marker
        let diff = diff_line_spans(
            LineKind::Add,
            "x",
            None,
            Some(9),
            &[],
            &[],
            false,
            false,
            2,
            &theme(),
        );
        assert_eq!(spans_text(&diff).find('+'), Some(7));
    }

    /// A folded hunk says so, and says it without moving the heading: the
    /// marker occupies gutter columns that were blank, so `@@` stays in the
    /// same place whether the body is shown or hidden.
    #[test]
    fn a_folded_hunk_draws_the_collapsed_marker_without_moving_its_header() {
        let open = hunk_header_line("@@ -1,4 +1,4 @@", false, false, 2, true, &theme()).0;
        let shut = hunk_header_line("@@ -1,4 +1,4 @@", false, false, 2, false, &theme()).0;

        assert_eq!(spans_text(&open.spans), " v     @@ -1,4 +1,4 @@");
        assert_eq!(spans_text(&shut.spans), " >     @@ -1,4 +1,4 @@");
        assert_eq!(
            spans_text(&open.spans).find("@@"),
            spans_text(&shut.spans).find("@@"),
            "the header does not move when the body is folded away"
        );
    }

    #[test]
    fn the_hunk_point_is_in_takes_the_undiluted_band_and_marks_point_in_the_gutter() {
        let (line, style) = hunk_header_line("@@ -1,4 +1,4 @@", true, true, 2, true, &theme());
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
            margin: None,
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
        let rendered: Vec<String> = crate::row::build_rows(&nodes, None, false, false)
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

    fn ref_row(margin: Option<(String, i64)>) -> wagit_view::node::Node {
        wagit_view::node::Node::Ref {
            kind: RefKind::Local,
            name: "main".into(),
            id: "refs/heads/main".into(),
            focus: RefFocus::Blank,
            focus_width: 1,
            ahead: 0,
            behind: 0,
            upstream: None,
            upstream_gone: false,
            summary: "a commit".into(),
            sha: "abc1234".into(),
            pad: 1,
            margin,
        }
    }

    fn active_margin_spec() -> MarginSpec {
        MarginSpec {
            margin: wagit_view::Margin {
                style: wagit_view::MarginStyle::Age,
                details: true,
                author_width: 18,
                shortstat: false,
            },
            total_width: 80,
            now: 60 * 60 * 24 * 3,
            utc_offset_seconds: 0,
        }
    }

    /// **A ref row with real margin data draws it** - the committer name
    /// shows up in the rendered line once the margin is active (#167).
    #[test]
    fn a_ref_row_with_margin_data_draws_the_committer() {
        let row = ref_row(Some(("Alice".to_string(), 0)));
        let rows = crate::row::build_rows(&[row], None, false, false);

        let (rendered, _) = row_line(&rows[0], &theme(), 0, false, 80, Some(active_margin_spec()));

        assert!(
            line_text(&rendered).contains("Alice"),
            "the committer should be drawn: {}",
            line_text(&rendered)
        );
    }

    /// **A ref row with no margin data reserves the columns and draws
    /// nothing** - magit's own bare `(magit-make-margin-overlay)`
    /// fallback, not invented placeholder text. The mutant this catches:
    /// falling through to `append_margin` with an empty author would
    /// still pass a "no name shown" check, so the assertion is on the
    /// row's overall *width* matching a row that did draw one, which only
    /// holds if the same number of columns were reserved either way.
    #[test]
    fn a_ref_row_with_no_margin_data_reserves_columns_but_draws_nothing() {
        let with_data = ref_row(Some(("Alice".to_string(), 0)));
        let without_data = ref_row(None);
        let rows = crate::row::build_rows(&[with_data, without_data], None, false, false);

        let (with_line, _) = row_line(&rows[0], &theme(), 0, false, 80, Some(active_margin_spec()));
        let (without_line, _) =
            row_line(&rows[1], &theme(), 0, false, 80, Some(active_margin_spec()));

        assert!(
            !line_text(&without_line).contains("Alice"),
            "no committer text: {}",
            line_text(&without_line)
        );
        assert_eq!(
            with_line.width(),
            without_line.width(),
            "the same number of columns is reserved either way"
        );
    }

    /// Without an active margin at all, nothing is reserved regardless of
    /// whether the row carries data - the ordinary case, since the read
    /// never even runs while the margin is off.
    #[test]
    fn with_no_margin_spec_a_ref_row_is_unchanged_by_its_own_data() {
        let with_data = ref_row(Some(("Alice".to_string(), 0)));
        let without_data = ref_row(None);
        let rows = crate::row::build_rows(&[with_data, without_data], None, false, false);

        let (with_line, _) = row_line(&rows[0], &theme(), 0, false, 80, None);
        let (without_line, _) = row_line(&rows[1], &theme(), 0, false, 80, None);

        assert_eq!(line_text(&with_line), line_text(&without_line));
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
                margin: None,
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
                        margin: None,
                    },
                    RemoteRef {
                        name: "main".into(),
                        is_head: true,
                        summary: "second commit, a longer summary line here".into(),
                        tip: "0123456789ab".into(),
                        focus_count: None,
                        margin: None,
                    },
                ],
            }],
            tags: vec![
                TagRef {
                    name: "v0.1.0".into(),
                    message: "second commit, a longer summary line here".into(),
                    tip: "0123456789ab".into(),
                    focus_count: None,
                    margin: None,
                },
                TagRef {
                    name: "v0.2.0".into(),
                    message: "annotated tag".into(),
                    tip: "0123456789ab".into(),
                    focus_count: None,
                    margin: None,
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
        let rendered: Vec<String> = crate::row::build_rows(&nodes, None, false, false)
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
            margin: None,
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
        let rendered: Vec<String> = crate::row::build_rows(&nodes, None, false, false)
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
                margin: None,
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
            crate::row::build_rows(&nodes, None, false, false)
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
                margin: None,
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
            crate::row::build_rows(&nodes, None, false, false)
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

    /// The shortstat a commit was read with reaches the drawn row - the
    /// `Node` to `Row` to `margin::render` hops, which nothing else here
    /// covers.
    ///
    /// **Built from `Node`s through `build_rows` on purpose.** A
    /// hand-built `Row::Commit` would not exercise `row.rs`'s own
    /// conversion, and that conversion dropping the field is precisely
    /// the regression this pins: passing `None` at the `append_margin`
    /// call site left the entire workspace green until this existed.
    #[test]
    fn a_commit_rows_margin_draws_the_shortstat_it_was_read_with() {
        let nodes = vec![wagit_view::node::Node::Commit {
            signature: None,
            sha: "63c7003".into(),
            summary: "two in one out".into(),
            decoration: None,
            author: "developer".into(),
            date: 0,
            shortstat: Some(Some(wagit_domain::types::ShortStat {
                files: 1,
                insertions: Some(2),
                deletions: Some(1),
            })),
            graph: String::new().into(),
        }];
        let rows = crate::row::build_rows(&nodes, None, false, false);
        let spec = MarginSpec {
            margin: wagit_view::Margin {
                // Both ignored under the shortstat style, which is part
                // of what this asserts: the author never appears.
                style: wagit_view::MarginStyle::Age,
                details: true,
                author_width: 18,
                shortstat: true,
            },
            total_width: 80,
            now: 60 * 60 * 24 * 3,
            utc_offset_seconds: 0,
        };

        let (rendered, _) = row_line(&rows[0], &theme(), 0, false, 80, Some(spec));

        // The counts take `magit-diffstat-added`/`-removed` and the file
        // count takes neither. Asserting the *text* alone passes with
        // every span painted one colour, which is what the segment split
        // exists to prevent - and with the two arms swapped, so the two
        // colours are asserted apart rather than merely both present.
        let faced: Vec<(&str, Option<ratatui::style::Color>)> = rendered
            .spans
            .iter()
            .filter(|span| !span.content.trim().is_empty())
            .map(|span| (span.content.as_ref(), span.style.fg))
            .collect();
        assert!(
            faced.contains(&("2+", Some(theme().diffstat_add))),
            "the insertion count is magit-diffstat-added: {faced:?}"
        );
        assert!(
            faced.contains(&("1-", Some(theme().diffstat_del))),
            "the deletion count is magit-diffstat-removed: {faced:?}"
        );
        assert!(
            faced
                .iter()
                .any(|(text, fg)| text.trim() == "1" && *fg == Some(theme().disabled)),
            "the file count is unfaced, as magit leaves it: {faced:?}"
        );

        let line = line_text(&rendered);
        assert!(line.starts_with("63c7003 two in one out"), "{line}");
        assert!(
            line.trim_end().ends_with("2+    1-   1"),
            "magit's `\"%5s %5s%4s\"`, insertions then deletions then \
             files: {line}"
        );
        assert!(
            !line.contains("developer") && !line.contains("3 days"),
            "the shortstat replaces the author and the age: {line}"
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
                shortstat: false,
            },
            total_width: 80,
            // Three days after the commit, so the age is spelled out.
            now: 60 * 60 * 24 * 3,
            utc_offset_seconds: 0,
        };

        let with = line_text(&row_line(&row, &theme(), 0, false, 80, Some(spec)).0);
        assert!(with.starts_with("+ 63c7003 a topic commit"), "{with}");
        assert!(with.contains("developer"), "the author column: {with}");
        assert!(with.trim_end().ends_with("3 days"), "the age: {with}");

        let without = line_text(&row_line(&row, &theme(), 0, false, 80, None).0);
        assert_eq!(without, "+ 63c7003 a topic commit");
    }

    /// A stash row is `stash@{N} <message>` and then the margin its buffer
    /// configures - `magit-log-wash-rev` draws one for the `stash` style
    /// too, and `magit-stashes-margin`'s INIT is t where
    /// `magit-status-margin`'s is nil. So the same row ages in the stashes
    /// buffer and draws nothing in the status buffer.
    ///
    /// Built from a `Node` rather than a hand-written `Row`, because the
    /// two margin fields being *carried* through `build_rows` is half of
    /// what is under test - a literal `Row` would assert them into
    /// existence.
    #[test]
    fn a_stash_row_draws_a_margin_only_where_the_buffer_has_one() {
        let nodes = [wagit_view::node::Node::Stash {
            index: 0,
            message: "On main: a stash".into(),
            author: "developer".into(),
            date: 0,
        }];
        let rows = crate::row::build_rows(&nodes, None, false, false);
        let spec = MarginSpec {
            margin: wagit_view::Margin {
                style: wagit_view::MarginStyle::Age,
                details: false,
                author_width: 18,
                shortstat: false,
            },
            total_width: 80,
            // Three days after it was stashed, so the age is spelled out.
            now: 60 * 60 * 24 * 3,
            utc_offset_seconds: 0,
        };

        let with = line_text(&row_line(&rows[0], &theme(), 0, false, 80, Some(spec)).0);
        assert!(with.starts_with("stash@{0} On main: a stash"), "{with}");
        assert!(with.trim_end().ends_with("3 days"), "the age: {with}");
        assert!(
            !with.contains("developer"),
            "AUTHOR is nil in magit-stashes-margin: {with}"
        );

        let without = line_text(&row_line(&rows[0], &theme(), 0, false, 80, None).0);
        assert_eq!(without, "stash@{0} On main: a stash");
    }

    /// `append_margin` reserves the margin's columns by measuring how much
    /// of the row's own text is already `used` and truncating past that
    /// budget - but a commit summary is real user-authored text and can
    /// hold CJK or emoji. Measuring `used` in characters instead of display
    /// columns undercounts such a summary, so the truncate-or-pad decision
    /// gets the wrong answer and the margin can be pushed clean off the
    /// frame's own width. This pins the invariant `append_margin` exists
    /// for: whatever the summary holds, the whole row - summary and margin
    /// together - never exceeds the width it was given.
    #[test]
    fn a_wide_character_summary_still_leaves_room_for_the_margin() {
        let row = Row::Commit {
            signature: None,
            sha: "1234567".into(),
            // 30 characters, 60 display columns - well past the ~50-column
            // budget `text_width` leaves once the margin below is
            // subtracted from `total_width`, but a char-count `used` would
            // read it as only 30 columns used and skip truncation entirely.
            summary: "中".repeat(30),
            decoration: None,
            author: "developer".into(),
            date: 0,
            shortstat: None,
            graph: "".into(),
        };
        let spec = MarginSpec {
            margin: wagit_view::Margin {
                style: wagit_view::MarginStyle::Age,
                details: true,
                author_width: 18,
                shortstat: false,
            },
            total_width: 80,
            now: 0,
            utc_offset_seconds: 0,
        };

        let (line, _) = row_line(&row, &theme(), 0, false, 80, Some(spec));

        assert!(
            line.width() <= 80,
            "row is {} columns wide, over its 80-column budget: {:?}",
            line.width(),
            line_text(&line)
        );
    }

    /// The merge-preview buffer's file heading, dumped from a real
    /// `magit-merge-preview-mode`:
    ///
    /// ```text
    /// new file   added.txt (added in remote)
    /// changed    f.txt (changed in both)
    /// ```
    ///
    /// Two things an ordinary diff row does not do: the word is
    /// merge-tree's (`changed`, where a diff says `modified`), and the
    /// status is repeated after the path. `merged` alone gets no suffix -
    /// magit sets its `long-status` to nil.
    /// **A file row wears the same `v`/`>` its section heading does**, and
    /// a file with nothing to fold wears neither. Magit gates its own
    /// indicator on `magit-section-content-p`
    /// (`magit-section-maybe-update-visibility-indicator`), and a live dump
    /// of an untracked file section reports `children=0 content=nil`, where
    /// a modified file's reports `children=2 content=t`.
    ///
    /// **The glyph is a knowing divergence.** `v`/`>` are magit's
    /// *graphical-frame* fringe bitmaps (`magit-fringe-bitmap>`/`-bitmapv`),
    /// and `magit-section-visibility-indicators`' docstring says terminal
    /// frames "do not have fringes and thus do not support the first form" -
    /// a terminal magit uses the second element, `("…" . t)`, appending an
    /// ellipsis to a collapsed heading and nothing to an expanded one. wagit
    /// keeps `v`/`>`: this is presentation, which the standing parity rule
    /// carves out, and the pair is already the convention across every
    /// buffer. Recorded so the next reader does not "fix" it toward `…`.
    #[test]
    fn a_file_row_wears_the_fold_marker_its_section_heading_wears() {
        use crate::row::build_rows;
        use wagit_view::node::Node;
        let file = |foldable| Node::File {
            path: "f.txt".into(),
            kind: ChangeKind::Modified,
            old_path: None,
            merge_status: None,
            foldable,
        };
        let hunk = || Node::Hunk {
            path: "f.txt".into(),
            hunk_index: 0,
            ranges: wagit_domain::types::HunkRanges {
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 1,
            },
            header: "@@ -1 +1 @@".into(),
        };
        let text = |nodes: &[Node]| {
            let rows = build_rows(nodes, None, true, false);
            line_text(&row_line(&rows[0], &theme(), 0, false, 80, None).0)
        };

        assert_eq!(
            text(&[file(true), hunk()]),
            "v modified   f.txt",
            "its hunks are on screen"
        );
        assert_eq!(
            text(&[file(true)]),
            "> modified   f.txt",
            "foldable, but its hunks are folded away"
        );
        assert_eq!(
            text(&[file(false)]),
            "modified   f.txt",
            "nothing to fold, so no indicator at all - magit's own gate"
        );
    }

    #[test]
    fn a_merge_preview_row_uses_merge_trees_own_words() {
        use wagit_domain::types::MergeStatus;
        // `expanded: None` keeps this test about the merge-preview *words*
        // rather than the fold marker, which has its own test.
        let row = |status: Option<MergeStatus>, kind| Row::File {
            path: "f.txt".into(),
            kind,
            old_path: None,
            merge_status: status,
            expanded: None,
        };
        let text = |row: &Row| line_text(&row_line(row, &theme(), 0, false, 80, None).0);

        assert_eq!(
            text(&row(Some(MergeStatus::ChangedInBoth), ChangeKind::Modified)),
            "changed    f.txt (changed in both)"
        );
        assert_eq!(
            text(&row(Some(MergeStatus::AddedInRemote), ChangeKind::Added)),
            "new file   f.txt (added in remote)"
        );
        assert_eq!(
            text(&row(Some(MergeStatus::Merged), ChangeKind::Modified)),
            "merged     f.txt",
            "the one status magit gives no suffix"
        );
        assert_eq!(
            text(&row(None, ChangeKind::Modified)),
            "modified   f.txt",
            "and an ordinary diff row is untouched"
        );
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
            tag: Some(wagit_domain::types::TagDistance {
                tag: "v1".into(),
                commits_since: 0,
            }),
            next_tag: None,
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
        let rendered: Vec<String> = crate::row::build_rows(&nodes, None, false, false)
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

    /// Emacs' own `%p` (#154): "All" whenever there is nothing to scroll,
    /// whatever the offset happens to be - an empty buffer included, since
    /// "the whole buffer fits" is trivially true of zero rows too.
    #[test]
    fn all_covers_a_short_buffer_regardless_of_offset() {
        assert_eq!(scroll_position(0, 10, 20), "All");
        assert_eq!(scroll_position(0, 10, 10), "All", "fits exactly");
        assert_eq!(scroll_position(0, 0, 20), "All", "an empty buffer");
        // The name's actual claim: the guard is on `total_rows`/
        // `viewport_height` alone, so an offset that could never arise in
        // practice (nothing to scroll to) still reads `All` rather than a
        // percentage - a version checking `offset == 0` first would pass
        // every assertion above this one unnoticed.
        assert_eq!(
            scroll_position(5, 10, 20),
            "All",
            "a nonzero offset changes nothing once the buffer already fits"
        );
    }

    /// `Top` and `Bot` are their own cases, not `0%`/`100%` - matching
    /// `%p`'s own three named answers rather than treating them as two
    /// points on the percentage scale.
    #[test]
    fn top_and_bot_are_named_not_percentages() {
        assert_eq!(scroll_position(0, 100, 10), "Top");
        // The last visible row is exactly the last row: offset 90, ten
        // rows tall, 90 + 10 == 100.
        assert_eq!(scroll_position(90, 100, 10), "Bot");
        // One row short of the bottom still reads short of it.
        assert_eq!(scroll_position(89, 100, 10), "89%");
    }

    #[test]
    fn a_middle_offset_is_the_floor_of_its_own_percentage() {
        assert_eq!(scroll_position(25, 100, 10), "25%");
        // offset 20 of 30 rows is 66.66...%, which floors to 66 and would
        // round to 67 - the two genuinely disagree here, unlike a case
        // such as 33/99 (33.33...%, which floors *and* rounds to 33 and so
        // cannot tell the two apart, the mistake a first cut of this test
        // made). Floor is the answer, matching a scrollbar's usual "at
        // least this far" reading rather than "nearest". `viewport_height`
        // 5 keeps this shy of the `Bot` boundary (20 + 5 < 30).
        assert_eq!(scroll_position(20, 30, 5), "66%");
    }
}

#[cfg(test)]
mod sticky_tests {
    use super::*;
    use wagit_domain::types::ChangeKind;

    fn file() -> Row {
        Row::File {
            path: "f.txt".into(),
            kind: ChangeKind::Modified,
            old_path: None,
            merge_status: None,
            expanded: Some(true),
        }
    }
    fn hunk() -> Row {
        Row::Hunk {
            path: "f.txt".into(),
            hunk_index: 0,
            header: "@@ -1 +1 @@".into(),
            highlighted: false,
            expanded: true,
        }
    }
    fn line() -> Row {
        crate::row::build_rows(
            &[wagit_view::node::Node::DiffLine {
                path: "f.txt".into(),
                hunk_index: 0,
                kind: LineKind::Add,
                text: "x".into(),
                old_lineno: None,
                new_lineno: Some(1),
            }],
            None,
            true,
            false,
        )
        .remove(0)
    }

    /// file, hunk, 4 lines, hunk, 4 lines
    fn rows() -> Vec<Row> {
        let mut r = vec![file(), hunk()];
        r.extend((0..4).map(|_| line()));
        r.push(hunk());
        r.extend((0..4).map(|_| line()));
        r
    }

    #[test]
    fn pins_the_file_and_the_hunk_once_both_scrolled_off() {
        assert_eq!(sticky_rows(&rows(), 9, Some(12)), vec![0, 6]);
    }

    #[test]
    fn pins_only_the_file_while_the_hunk_is_the_top_row() {
        assert_eq!(sticky_rows(&rows(), 6, Some(8)), vec![0]);
    }

    #[test]
    fn pins_nothing_at_the_top_or_when_the_selection_would_be_covered() {
        assert!(
            sticky_rows(&rows(), 0, Some(0)).is_empty(),
            "control: unscrolled"
        );
        assert!(
            sticky_rows(&rows(), 9, Some(9)).is_empty(),
            "point stays visible"
        );
        assert!(
            sticky_rows(&rows(), 9, Some(10)).is_empty(),
            "second pinned slot too"
        );
    }

    #[test]
    fn pins_nothing_outside_a_file_body() {
        let rows = vec![Row::Spacer, line(), line()];
        assert!(sticky_rows(&rows, 1, None).is_empty());
    }
}

#[cfg(test)]
mod signature_colour_tests {
    use super::*;
    use wagit_domain::types::SignatureStatus as S;

    /// `=S`'s only visible effect is the hash's colour, so the mapping is
    /// the feature. Each verdict gets its own `magit-signature-*` face,
    /// resolved through `doom-one` - and `expired-key` is deliberately a
    /// *different* orange from `expired`, because `doom-themes-base`
    /// overrides six of the seven faces and leaves that one on magit's own
    /// `defface`.
    #[test]
    fn each_verdict_paints_the_hash_its_own_colour() {
        let theme = crate::theme::doom_one_theme();

        assert_eq!(
            signature_colour(Some(S::Good), &theme),
            theme.signature_good
        );
        assert_eq!(signature_colour(Some(S::Bad), &theme), theme.signature_bad);
        assert_eq!(
            signature_colour(Some(S::Untrusted), &theme),
            theme.signature_untrusted
        );
        assert_eq!(
            signature_colour(Some(S::Revoked), &theme),
            theme.signature_revoked
        );
        assert_eq!(
            signature_colour(Some(S::Error), &theme),
            theme.signature_error
        );
        assert_ne!(
            signature_colour(Some(S::Expired), &theme),
            signature_colour(Some(S::ExpiredKey), &theme),
            "two different oranges, and the distinction is doom-themes-base's"
        );
    }

    /// **`N` and "not asked for" are the same colour and different facts.**
    /// magit's own pcase folds `?N` and `_` onto `magit-hash`, so the
    /// colour is right; the type keeps them apart because only one of them
    /// is git's answer.
    #[test]
    fn an_unsigned_commit_and_an_unasked_one_both_take_the_hash_colour() {
        let theme = crate::theme::doom_one_theme();

        assert_eq!(signature_colour(Some(S::None), &theme), theme.commit_sha);
        assert_eq!(signature_colour(None, &theme), theme.commit_sha);
    }
}
