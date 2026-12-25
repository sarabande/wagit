//! `Node`, styled: reintroduces the fold-affordance marker and the
//! word-level refinement that `wagit_view::Node` deliberately doesn't
//! carry - built fresh from the `View`'s rows each frame (ratatui is
//! immediate-mode; there's no persistent widget tree to patch in place).
//! Holds the `Row` model, split from the tree-walk itself (which lives in
//! `wagit-app`'s `outline/build.rs` and knows nothing about styling).

use wagit_domain::types::ChangeKind;
use wagit_view::node::{LineKind, Node, RefFocus, RefKind, SectionKind};

use crate::refine::{Ranges, refine_hunk};

/// Which hunk point is currently inside, as `(path, hunk_index)`. Magit
/// highlights the *section* point is in rather than a single line, and
/// refines only that hunk - both of which need this one fact, so it is
/// resolved once per frame and threaded in rather than re-derived per row.
pub type HighlightedHunk<'a> = Option<(&'a str, usize)>;

#[derive(Debug)]
pub enum Row {
    SectionHeader {
        title: String,
        kind: SectionKind,
        expanded: bool,
    },
    File {
        path: String,
        kind: ChangeKind,
        old_path: Option<String>,
        /// See `Node::File`'s own field: the merge-preview buffer's
        /// heading words are magit's for that buffer alone.
        merge_status: Option<wagit_domain::types::MergeStatus>,
        /// `Some(true)` shows its hunks, `Some(false)` has them folded
        /// away, `None` has none to fold and draws no marker at all -
        /// magit's `magit-section-content-p` gate, and the reason this is
        /// three-state where `SectionHeader::expanded` is a plain `bool`.
        expanded: Option<bool>,
    },
    Hunk {
        path: String,
        hunk_index: usize,
        header: String,
        highlighted: bool,
        /// Whether its body is on screen. A plain `bool`, not the
        /// three-state `File::expanded`: a hunk always carries at least
        /// one line, so "no line row follows" can only mean folded, where
        /// a file can genuinely have no hunks to fold.
        expanded: bool,
    },
    DiffLine {
        kind: LineKind,
        text: String,
        old_lineno: Option<u32>,
        new_lineno: Option<u32>,
        /// Byte ranges of the words that differ from this line's
        /// counterpart. Only ever non-empty inside the highlighted hunk -
        /// magit refines the hunk point is in and nothing else.
        refine: Ranges,
        /// Token colours from tree-sitter (#179); empty unless the
        /// opt-in syntax setting is on and the file's language is known.
        syntax: Vec<crate::syntax::Span>,
        highlighted: bool,
    },
    Commit {
        sha: String,
        summary: String,
        decoration: Option<String>,
        /// The margin's two fields, carried through so `row_line` can draw
        /// it at the row's right edge once it knows the width.
        author: String,
        date: i64,
        /// What the margin draws instead of those two once `L x` is on -
        /// see `wagit_view::Margin::shortstat`.
        shortstat: Option<Option<wagit_domain::types::ShortStat>>,
        /// The lanes drawn between the hash and the summary, verbatim.
        /// Empty in the status buffer, which magit builds without
        /// `--graph`.
        graph: wagit_domain::types::GraphArt,
        /// git's `%G?` verdict, which colours the hash.
        signature: Option<wagit_domain::types::SignatureStatus>,
    },
    /// A `--graph` fork/join line. `pad` is the indent that lines its
    /// lanes up under the commit rows: magit inserts `(1+ abbrev)` spaces,
    /// one number for the whole buffer rather than per row, which is what
    /// `graph_pad` reproduces.
    GraphLine {
        graph: wagit_domain::types::GraphArt,
        pad: usize,
    },
    /// One line of `-h`/`++header`'s block. Padded like a
    /// [`Row::GraphLine`] and for the same reason: git prefixes every one
    /// of these with the graph columns, so they line up under the commit
    /// only once the hash column's width is added back.
    HeaderLine {
        graph: wagit_domain::types::GraphArt,
        text: String,
        pad: usize,
    },
    /// `stash@{N} <message>`, and the margin fields behind it - drawn in
    /// the stashes buffer, where `magit-stashes-margin` is on, and carried
    /// unused in the status buffer, where `magit-status-margin` is not.
    Stash {
        index: u32,
        message: String,
        author: String,
        date: i64,
    },
    /// One diffstat line. The `+`/`-` bar is not built here: how many
    /// columns it gets depends on the frame, which only `row_line` knows.
    ///
    /// `widest` is the largest total in the same stat block, because git
    /// scales every bar against *that* rather than against each row's own
    /// count - which is why a 13-line change next to a 338-line one draws
    /// two marks and not thirteen.
    DiffStatFile {
        path: String,
        added: usize,
        removed: usize,
        widest: usize,
    },
    Process {
        code: i32,
        command: String,
        expanded: bool,
    },
    Output {
        text: String,
    },
    /// A revision buffer's `Author:`/`Parent:`/... line. The label is drawn
    /// dimmed and padded to magit's own 12-column gutter, which is what
    /// lines the values up into a block.
    RevisionField {
        label: &'static str,
        value: String,
    },
    /// One line of a commit's message in the revision buffer.
    MessageLine {
        text: String,
    },
    /// One row of the refs buffer: a branch or a tag, with magit's focus
    /// column, its counts against its own upstream, and the padding the
    /// builder already sized.
    Ref {
        kind: RefKind,
        name: String,
        focus: RefFocus,
        focus_width: usize,
        ahead: u32,
        behind: u32,
        upstream: Option<String>,
        upstream_gone: bool,
        summary: String,
        pad: usize,
        /// The tip's committer name and date - `None` when the margin
        /// was not read (invisible, or the lookup failed), which draws
        /// magit's own bare-overlay fallback: reserved columns, no text
        /// (#167).
        margin: Option<(String, i64)>,
    },
    /// One `git cherry -v` line under an expanded ref row.
    Cherry {
        equivalent: bool,
        sha: String,
        summary: String,
        indent: usize,
        /// Drawn only where the buffer has a margin - the cherry buffer
        /// does, the refs buffer does not.
        author: String,
        date: i64,
    },
    /// One reflog row: the hash, the row's number, the action column and
    /// the message.
    Reflog {
        sha: String,
        index: usize,
        action: String,
        summary: String,
        author: String,
        date: i64,
    },
    /// Magit's "(empty)" for a revision with no diff of its own.
    Empty,
    /// One row of the modules-list buffer - see `Node::Submodule`.
    Submodule {
        path: String,
        branch: Option<String>,
        version: Option<String>,
        unpulled_from_push_remote: Option<u32>,
        unpulled_from_upstream: Option<u32>,
        unpushed_to_push_remote: Option<u32>,
        unpushed_to_upstream: Option<u32>,
        stash_count: u32,
        branch_count: u32,
    },
    Spacer,
}

/// A `Node::SectionHeader` is "expanded" iff `build_nodes` actually emitted
/// its children - collapsed sections still get a header (so folding it
/// again works), immediately followed by either nothing (the trailing
/// RecentCommits section, which has no closing `Spacer`) or a `Spacer`
/// (every other section, which always pushes one whether expanded or not).
/// So: header followed by real content == expanded, header followed by
/// `Spacer`/end-of-list/another header == collapsed.
///
/// **A `(diffstat)` heading is the exception** (#107): it is the section's
/// own content rather than the next section, so a stash section whose
/// first child is its diffstat is expanded. Without that carve-out the
/// lookahead read every expanded stash section as collapsed and drew the
/// folded marker over a body that was fully on screen.
fn section_is_expanded(nodes: &[Node], header_index: usize) -> bool {
    match nodes.get(header_index + 1) {
        None | Some(Node::Spacer) => false,
        Some(Node::SectionHeader {
            kind: SectionKind::DiffStat,
            ..
        }) => true,
        Some(Node::SectionHeader { .. }) => false,
        Some(_) => true,
    }
}

/// The largest `added + removed` in the diffstat block `index` belongs to -
/// the denominator git scales that block's bars by.
///
/// **Per block, not per buffer** (#107). git computes bar widths within one
/// `--stat` invocation, and a stash buffer's three sections are three
/// separate ones, so each scales by its own widest file. This used to scan
/// the whole node list on the stated assumption that a buffer has at most
/// one stat block; with three, the Staged and Untracked blocks were scaled
/// by whatever the Unstaged block's widest file happened to be and drew
/// bars git would have drawn longer.
///
/// The block is the contiguous run of `DiffStatFile` rows containing
/// `index` - they are emitted as one unbroken run under their heading, so
/// the first non-stat row in either direction bounds it.
fn widest_stat(nodes: &[Node], index: usize) -> usize {
    let is_stat = |n: &Node| matches!(n, Node::DiffStatFile { .. });
    let start = nodes[..=index]
        .iter()
        .rposition(|n| !is_stat(n))
        .map_or(0, |i| i + 1);
    nodes[start..]
        .iter()
        .take_while(|n| is_stat(n))
        .filter_map(|n| match n {
            Node::DiffStatFile { added, removed, .. } => Some(added + removed),
            _ => None,
        })
        .max()
        .unwrap_or(0)
}

/// How far a fork/join line is indented so its lanes sit under the commit
/// rows': the abbreviated hash's width plus the space after it.
///
/// Magit computes this once per buffer - `(make-string (1+ abbrev) ?\s)`,
/// where `abbrev` is `(magit-abbrev-length)` - rather than per row, so a
/// hash that git had to lengthen for uniqueness does not shift its
/// neighbours' lanes. Reading the first commit row reproduces that.
fn graph_pad(nodes: &[Node]) -> usize {
    nodes
        .iter()
        .find_map(|n| match n {
            Node::Commit { sha, .. } => Some(sha.chars().count() + 1),
            _ => None,
        })
        .unwrap_or(0)
}

/// Turns a flat `Node` list into `Row`s, re-adding the fold marker and -
/// for the one hunk point is in - word-level refinement.
///
/// Consecutive `Node::DiffLine`s sharing the same `(path, hunk_index)` are
/// still gathered into one batch, as they were for syntax highlighting
/// before it was dropped, because refinement is likewise a property of a
/// whole hunk: a removed line only has something to refine against once
/// the added lines following it are in hand.
pub fn build_rows(
    nodes: &[Node],
    highlighted: HighlightedHunk<'_>,
    refine: bool,
    syntax: bool,
) -> Vec<Row> {
    let mut rows = Vec::with_capacity(nodes.len());
    let mut i = 0;
    while i < nodes.len() {
        match &nodes[i] {
            Node::SectionHeader { title, kind } => {
                rows.push(Row::SectionHeader {
                    title: title.clone(),
                    kind: *kind,
                    expanded: section_is_expanded(nodes, i),
                });
                i += 1;
            }
            Node::Reflog {
                sha,
                index,
                action,
                summary,
                author,
                date,
            } => {
                rows.push(Row::Reflog {
                    sha: sha.clone(),
                    index: *index,
                    action: action.clone(),
                    summary: summary.clone(),
                    author: author.clone(),
                    date: *date,
                });
                i += 1;
            }
            Node::Cherry {
                equivalent,
                sha,
                summary,
                indent,
                author,
                date,
            } => {
                rows.push(Row::Cherry {
                    equivalent: *equivalent,
                    sha: sha.clone(),
                    summary: summary.clone(),
                    indent: *indent,
                    author: author.clone(),
                    date: *date,
                });
                i += 1;
            }
            Node::Ref {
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
                margin,
                ..
            } => {
                rows.push(Row::Ref {
                    kind: *kind,
                    name: name.clone(),
                    focus: *focus,
                    focus_width: *focus_width,
                    ahead: *ahead,
                    behind: *behind,
                    margin: margin.clone(),
                    upstream: upstream.clone(),
                    upstream_gone: *upstream_gone,
                    summary: summary.clone(),
                    pad: *pad,
                });
                i += 1;
            }
            Node::File {
                path,
                kind,
                old_path,
                merge_status,
                foldable,
            } => {
                rows.push(Row::File {
                    path: path.clone(),
                    kind: *kind,
                    old_path: old_path.clone(),
                    merge_status: *merge_status,
                    // A file that can fold shows which way it is folded;
                    // one that cannot shows nothing, matching magit's own
                    // `magit-section-content-p` gate. The lookahead is only
                    // consulted once `foldable` says there is something to
                    // look for - see `Node::File::foldable`.
                    expanded: foldable.then(|| matches!(nodes.get(i + 1), Some(Node::Hunk { .. }))),
                });
                i += 1;
            }
            Node::Hunk {
                path,
                hunk_index,
                header,
                ..
            } => {
                let highlighted = highlighted == Some((path.as_str(), *hunk_index));
                rows.push(Row::Hunk {
                    path: path.clone(),
                    hunk_index: *hunk_index,
                    header: header.clone(),
                    highlighted,
                    expanded: matches!(nodes.get(i + 1), Some(Node::DiffLine { .. })),
                });
                i += 1;
            }
            Node::DiffLine {
                path, hunk_index, ..
            } => {
                let (hunk_path, this_hunk) = (path.clone(), *hunk_index);
                let mut lines = Vec::new();
                while let Some(Node::DiffLine {
                    path,
                    hunk_index,
                    kind,
                    text,
                    old_lineno,
                    new_lineno,
                }) = nodes.get(i)
                {
                    if *path != hunk_path || *hunk_index != this_hunk {
                        break;
                    }
                    lines.push((*kind, text.clone(), *old_lineno, *new_lineno));
                    i += 1;
                }
                let is_highlighted = highlighted == Some((hunk_path.as_str(), this_hunk));
                // Refinement is the expensive part of drawing a diff, and
                // magit only ever shows it for the hunk point is in - so a
                // buffer full of unfocused hunks costs nothing here.
                let refined = if is_highlighted && refine {
                    let pairs: Vec<(LineKind, &str)> =
                        lines.iter().map(|(k, t, ..)| (*k, t.as_str())).collect();
                    refine_hunk(&pairs)
                } else {
                    vec![Ranges::new(); lines.len()]
                };
                let coloured = if syntax {
                    let pairs: Vec<(LineKind, &str)> =
                        lines.iter().map(|(k, t, ..)| (*k, t.as_str())).collect();
                    crate::syntax::highlight_hunk(&hunk_path, &pairs)
                } else {
                    vec![Vec::new(); lines.len()]
                };
                for (((kind, text, old_lineno, new_lineno), refine), syntax) in
                    lines.into_iter().zip(refined).zip(coloured)
                {
                    rows.push(Row::DiffLine {
                        kind,
                        text,
                        old_lineno,
                        new_lineno,
                        refine,
                        syntax,
                        highlighted: is_highlighted,
                    });
                }
            }
            Node::Commit {
                sha,
                summary,
                decoration,
                author,
                date,
                shortstat,
                graph,
                signature,
            } => {
                rows.push(Row::Commit {
                    sha: sha.clone(),
                    signature: *signature,
                    summary: summary.clone(),
                    decoration: decoration.clone(),
                    author: author.clone(),
                    date: *date,
                    shortstat: *shortstat,
                    graph: graph.clone(),
                });
                i += 1;
            }
            Node::GraphLine { graph } => {
                rows.push(Row::GraphLine {
                    graph: graph.clone(),
                    pad: graph_pad(nodes),
                });
                i += 1;
            }
            Node::HeaderLine { graph, text } => {
                rows.push(Row::HeaderLine {
                    graph: graph.clone(),
                    text: text.clone(),
                    pad: graph_pad(nodes),
                });
                i += 1;
            }
            Node::DiffStatFile {
                path,
                added,
                removed,
            } => {
                rows.push(Row::DiffStatFile {
                    path: path.clone(),
                    added: *added,
                    removed: *removed,
                    widest: widest_stat(nodes, i),
                });
                i += 1;
            }
            Node::Stash {
                index,
                message,
                author,
                date,
            } => {
                rows.push(Row::Stash {
                    index: *index,
                    message: message.clone(),
                    author: author.clone(),
                    date: *date,
                });
                i += 1;
            }
            Node::Process {
                code,
                command,
                expanded,
            } => {
                rows.push(Row::Process {
                    code: *code,
                    command: command.clone(),
                    expanded: *expanded,
                });
                i += 1;
            }
            Node::Output { text } => {
                rows.push(Row::Output { text: text.clone() });
                i += 1;
            }
            // `(longer)`'s own text is magit's, verbatim - and unlike a
            // process/shortlog `Node::Output` (never a stop),
            // `Node::LogLimitReached` *is* one (#164); the two Node kinds
            // share this Row deliberately, since the navigability
            // difference lives one layer up, in `navigable_stops`, not in
            // how the row is drawn.
            Node::LogLimitReached => {
                rows.push(Row::Output {
                    text: "Type + to show more history".to_string(),
                });
                i += 1;
            }
            // Which section a header line opens changes where `n` stops,
            // not how the line is drawn: magit gives these rows no fold
            // marker and no face of their own, the whole block coming back
            // unpropertized from a real revision buffer.
            Node::RevisionField { label, value, .. } => {
                rows.push(Row::RevisionField {
                    label,
                    value: value.clone(),
                });
                i += 1;
            }
            Node::MessageLine { text } => {
                rows.push(Row::MessageLine { text: text.clone() });
                i += 1;
            }
            Node::Empty => {
                rows.push(Row::Empty);
                i += 1;
            }
            Node::Submodule {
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
                rows.push(Row::Submodule {
                    path: path.clone(),
                    branch: branch.clone(),
                    version: version.clone(),
                    unpulled_from_push_remote: *unpulled_from_push_remote,
                    unpulled_from_upstream: *unpulled_from_upstream,
                    unpushed_to_push_remote: *unpushed_to_push_remote,
                    unpushed_to_upstream: *unpushed_to_upstream,
                    stash_count: *stash_count,
                    branch_count: *branch_count,
                });
                i += 1;
            }
            Node::Spacer => {
                rows.push(Row::Spacer);
                i += 1;
            }
        }
    }
    rows
}

/// Which hunk the cursor is inside, given the outline rows and the
/// selected index. Point on a hunk header counts as being in that hunk, as
/// does point on any of its diff lines - matching magit, where a diff line
/// is not itself a section and the enclosing hunk is the smallest thing
/// that can be highlighted. `None` for a selection anywhere else, so
/// resting on a file heading or a commit lights up no hunk at all.
pub fn hunk_at(nodes: &[Node], selected: Option<usize>) -> HighlightedHunk<'_> {
    match nodes.get(selected?)? {
        Node::Hunk {
            path, hunk_index, ..
        }
        | Node::DiffLine {
            path, hunk_index, ..
        } => Some((path.as_str(), *hunk_index)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wagit_view::node::SectionKind;

    fn diff_line(path: &str, hunk_index: usize, kind: LineKind, text: &str) -> Node {
        Node::DiffLine {
            path: path.into(),
            hunk_index,
            kind,
            text: text.into(),
            old_lineno: Some(1),
            new_lineno: Some(1),
        }
    }

    /// A hunk whose one line was rewritten, so refinement has something to
    /// mark.
    fn rewritten_hunk() -> Vec<Node> {
        vec![
            Node::Hunk {
                path: "a.rs".into(),
                hunk_index: 0,
                ranges: wagit_domain::types::HunkRanges {
                    old_start: 1,
                    old_count: 1,
                    new_start: 1,
                    new_count: 1,
                },
                header: "@@".into(),
            },
            diff_line("a.rs", 0, LineKind::Del, "let total = one + two;"),
            diff_line("a.rs", 0, LineKind::Add, "let total = one + three;"),
        ]
    }

    fn refined_ranges(rows: &[Row]) -> usize {
        rows.iter()
            .filter_map(|r| match r {
                Row::DiffLine { refine, .. } => Some(refine.len()),
                _ => None,
            })
            .sum()
    }

    /// `D t` is `magit-diff-toggle-refine-hunk`, and turning it off has to
    /// reach the rows - refinement is applied while they are built, so the
    /// flag travels on the `View` rather than being read at paint time.
    #[test]
    fn refinement_off_leaves_even_the_focused_hunk_unmarked() {
        let nodes = rewritten_hunk();

        let on = build_rows(&nodes, Some(("a.rs", 0)), true, false);
        let off = build_rows(&nodes, Some(("a.rs", 0)), false, false);

        assert!(refined_ranges(&on) > 0, "the focused hunk is refined");
        assert_eq!(refined_ranges(&off), 0);
    }

    #[test]
    fn a_section_header_followed_by_a_file_is_expanded() {
        let nodes = vec![
            Node::SectionHeader {
                title: "Unstaged changes (1)".into(),
                kind: SectionKind::Unstaged,
            },
            Node::File {
                path: "a.txt".into(),
                kind: ChangeKind::Modified,
                old_path: None,
                merge_status: None,
                foldable: true,
            },
            Node::Spacer,
        ];
        let rows = build_rows(&nodes, None, true, false);
        assert!(matches!(
            &rows[0],
            Row::SectionHeader { expanded: true, .. }
        ));
    }

    #[test]
    fn a_section_header_followed_immediately_by_a_spacer_is_collapsed() {
        let nodes = vec![
            Node::SectionHeader {
                title: "Unstaged changes (1)".into(),
                kind: SectionKind::Unstaged,
            },
            Node::Spacer,
        ];
        let rows = build_rows(&nodes, None, true, false);
        assert!(matches!(
            &rows[0],
            Row::SectionHeader {
                expanded: false,
                ..
            }
        ));
    }

    #[test]
    fn a_trailing_section_header_with_nothing_after_it_is_collapsed() {
        let nodes = vec![Node::SectionHeader {
            title: "Recent commits".into(),
            kind: SectionKind::RecentCommits,
        }];
        let rows = build_rows(&nodes, None, true, false);
        assert!(matches!(
            &rows[0],
            Row::SectionHeader {
                expanded: false,
                ..
            }
        ));
    }

    #[test]
    fn a_trailing_section_header_followed_by_a_commit_is_expanded() {
        let nodes = vec![
            Node::SectionHeader {
                title: "Recent commits".into(),
                kind: SectionKind::RecentCommits,
            },
            Node::Commit {
                signature: None,
                sha: "abc1234".into(),
                summary: "hi".into(),
                decoration: None,
                author: "Test".into(),
                date: 0,
                shortstat: None,
                graph: String::new().into(),
            },
        ];
        let rows = build_rows(&nodes, None, true, false);
        assert!(matches!(
            &rows[0],
            Row::SectionHeader { expanded: true, .. }
        ));
    }

    #[test]
    fn diff_lines_carry_their_line_numbers_and_kind_through_to_the_row() {
        let nodes = vec![Node::DiffLine {
            path: "main.rs".into(),
            hunk_index: 0,
            kind: LineKind::Add,
            text: "fn main() {}".into(),
            old_lineno: None,
            new_lineno: Some(12),
        }];
        let rows = build_rows(&nodes, None, true, false);
        let Row::DiffLine {
            kind,
            text,
            old_lineno,
            new_lineno,
            ..
        } = &rows[0]
        else {
            unreachable!()
        };
        assert_eq!(*kind, LineKind::Add);
        assert_eq!(text, "fn main() {}");
        assert_eq!((*old_lineno, *new_lineno), (None, Some(12)));
    }

    #[test]
    fn consecutive_diff_lines_from_the_same_hunk_stay_in_order() {
        let nodes = vec![
            diff_line("main.rs", 0, LineKind::Context, "fn main() {"),
            diff_line("main.rs", 0, LineKind::Add, "    let x = 1;"),
            diff_line("main.rs", 0, LineKind::Context, "}"),
        ];
        let rows = build_rows(&nodes, None, true, false);
        let kinds: Vec<LineKind> = rows
            .iter()
            .map(|r| match r {
                Row::DiffLine { kind, .. } => *kind,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(
            kinds,
            vec![LineKind::Context, LineKind::Add, LineKind::Context]
        );
    }

    #[test]
    fn diff_lines_from_different_hunks_are_batched_separately() {
        let nodes = vec![
            diff_line("a.txt", 0, LineKind::Add, "one"),
            diff_line("a.txt", 1, LineKind::Add, "two"),
        ];
        assert_eq!(build_rows(&nodes, None, true, false).len(), 2);
    }

    /// Magit refines the hunk point is in and no other, so an unfocused
    /// hunk must come back with no ranges even though its lines would
    /// refine perfectly well on their own.
    #[test]
    fn only_the_highlighted_hunk_is_refined() {
        let nodes = vec![
            diff_line("a.rs", 0, LineKind::Del, "let x = 1;"),
            diff_line("a.rs", 0, LineKind::Add, "let y = 1;"),
            diff_line("a.rs", 1, LineKind::Del, "let p = 2;"),
            diff_line("a.rs", 1, LineKind::Add, "let q = 2;"),
        ];

        let rows = build_rows(&nodes, Some(("a.rs", 0)), true, false);
        let refined: Vec<bool> = rows
            .iter()
            .map(|r| match r {
                Row::DiffLine { refine, .. } => !refine.is_empty(),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(refined, vec![true, true, false, false]);
    }

    #[test]
    fn the_highlighted_flag_covers_a_hunk_header_and_its_lines_together() {
        let nodes = vec![
            Node::Hunk {
                path: "a.rs".into(),
                hunk_index: 0,
                ranges: wagit_domain::types::HunkRanges {
                    old_start: 1,
                    old_count: 1,
                    new_start: 1,
                    new_count: 1,
                },
                header: "@@ -1 +1 @@".into(),
            },
            diff_line("a.rs", 0, LineKind::Add, "one"),
            Node::Hunk {
                path: "a.rs".into(),
                hunk_index: 1,
                ranges: wagit_domain::types::HunkRanges {
                    old_start: 1,
                    old_count: 1,
                    new_start: 1,
                    new_count: 1,
                },
                header: "@@ -9 +9 @@".into(),
            },
            diff_line("a.rs", 1, LineKind::Add, "two"),
        ];

        let rows = build_rows(&nodes, Some(("a.rs", 0)), true, false);
        let flags: Vec<bool> = rows
            .iter()
            .map(|r| match r {
                Row::Hunk { highlighted, .. } | Row::DiffLine { highlighted, .. } => *highlighted,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(flags, vec![true, true, false, false]);
    }

    /// Magit indents a fork/join line by `(1+ abbrev)` - the hash's width
    /// *and* the space after it - so its lanes land in the same columns as
    /// the commit rows'. One short of that shifts every lane left by one.
    #[test]
    fn a_fork_line_is_padded_past_the_hash_and_the_space_after_it() {
        let nodes = vec![
            Node::Commit {
                signature: None,
                sha: "a4f06f2e51be".into(),
                summary: "Merge side".into(),
                decoration: None,
                author: "developer".into(),
                date: 0,
                shortstat: None,
                graph: "*   ".into(),
            },
            Node::GraphLine {
                graph: "|\\  ".into(),
            },
        ];

        let rows = build_rows(&nodes, None, true, false);

        let Row::GraphLine { pad, .. } = &rows[1] else {
            panic!("expected a graph line, got {:?}", rows[1]);
        };
        assert_eq!(*pad, "a4f06f2e51be".len() + 1);
    }

    /// The two-node test above pins `graph_pad`'s formula; this pins that
    /// it stays *one* number across a whole realistic history, not just
    /// the first pair - and specifically that it is the *first* commit in
    /// the buffer that decides it, not whichever commit happens to sit
    /// nearest a given graph line. The node shape is `wagit-git/tests/
    /// log.rs`'s own `a_merge_draws_forking_lanes_and_commit_less_lines`
    /// fixture - a real `main`/`side` fork and rejoin - with one twist a
    /// same-length fixture can't discriminate: `on main`'s hash is
    /// disambiguated to 10 characters (a real git repository does this to
    /// an individual commit on a hash collision, the same reasoning
    /// `graph_pad` already follows), while every other hash stays the ordinary 7.
    /// A "nearest preceding commit" implementation would pad the second
    /// fork line (`|/  `, sitting right after `on main`) to 11; only a
    /// buffer-wide first-commit implementation pads it to 8 like the
    /// first.
    #[test]
    fn every_graph_line_in_a_real_merges_history_shares_one_pad() {
        let commit = |sha: &str, graph: &str, summary: &str| Node::Commit {
            signature: None,
            sha: sha.into(),
            summary: summary.into(),
            decoration: None,
            author: "developer".into(),
            date: 0,
            shortstat: None,
            graph: graph.into(),
        };
        let nodes = vec![
            commit("abc1234", "*   ", "Merge side"),
            Node::GraphLine {
                graph: "|\\  ".into(),
            },
            commit("def5678", "| * ", "on the side branch"),
            commit("1112222aa", "* | ", "on main"),
            Node::GraphLine {
                graph: "|/  ".into(),
            },
            commit("3334444", "* ", "initial commit"),
        ];

        let rows = build_rows(&nodes, None, true, false);
        let pads: Vec<usize> = rows
            .iter()
            .filter_map(|r| match r {
                Row::GraphLine { pad, .. } => Some(*pad),
                _ => None,
            })
            .collect();

        assert_eq!(pads, vec!["abc1234".len() + 1, "abc1234".len() + 1]);
    }

    /// `++header`'s lines take the same indent, and have to: git prefixes
    /// every one of them with the graph columns, so without the hash
    /// column added back the whole block sits one hash-width left of the
    /// lanes it belongs to. Dumped from a real magit `++header` buffer,
    /// where `Author:` starts at column 15 beside a 12-character hash and
    /// a one-lane graph.
    #[test]
    fn a_header_line_is_padded_like_a_fork_line() {
        let nodes = vec![
            Node::Commit {
                signature: None,
                sha: "482d5a935772".into(),
                summary: "third, committed by someone else".into(),
                decoration: None,
                author: "A Dev".into(),
                date: 0,
                shortstat: None,
                graph: "* ".into(),
            },
            Node::HeaderLine {
                graph: "| ".into(),
                text: "Author:    A Dev <dev@example.com>".into(),
            },
        ];

        let rows = build_rows(&nodes, None, true, false);

        let Row::HeaderLine { pad, graph, text } = &rows[1] else {
            panic!("expected a header line, got {:?}", rows[1]);
        };
        assert_eq!(*pad, "482d5a935772".len() + 1);
        assert_eq!(
            pad + graph.len(),
            15,
            "`Author:` starts at column 15, as the dump shows"
        );
        assert!(text.starts_with("Author:"));
    }

    #[test]
    fn point_on_a_diff_line_highlights_its_enclosing_hunk() {
        let nodes = vec![
            Node::Hunk {
                path: "a.rs".into(),
                hunk_index: 3,
                ranges: wagit_domain::types::HunkRanges {
                    old_start: 1,
                    old_count: 1,
                    new_start: 1,
                    new_count: 1,
                },
                header: "@@".into(),
            },
            diff_line("a.rs", 3, LineKind::Add, "one"),
        ];
        assert_eq!(hunk_at(&nodes, Some(0)), Some(("a.rs", 3)));
        assert_eq!(hunk_at(&nodes, Some(1)), Some(("a.rs", 3)));
    }

    #[test]
    fn point_outside_a_hunk_highlights_none() {
        let nodes = vec![
            Node::File {
                path: "a.rs".into(),
                kind: ChangeKind::Modified,
                old_path: None,
                merge_status: None,
                foldable: true,
            },
            Node::Spacer,
        ];
        assert_eq!(hunk_at(&nodes, Some(0)), None);
        assert_eq!(hunk_at(&nodes, None), None);
        assert_eq!(hunk_at(&nodes, Some(99)), None);
    }

    /// Every other test in this module hand-builds a `Vec<Node>` - this one
    /// wires the real `wagit_app::outline::build_nodes` output through
    /// `build_rows`, so the `section_is_expanded` lookahead is exercised
    /// against actual `build_nodes` output (including the un-Spacer'd
    /// trailing `RecentCommits` section), not just synthetic node lists
    /// that happen to match its assumptions.
    #[test]
    fn build_rows_over_a_real_build_nodes_output_marks_expanded_and_collapsed_sections_correctly() {
        use wagit_app::outline::{FoldState, build_nodes};
        use wagit_domain::types::{
            Branch, ChangeKind, Commit as DomainCommit, FileEntry, RepoSnapshot,
        };

        let branch = Branch {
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
        };
        let snapshot = RepoSnapshot {
            branch,
            merging: None,
            untracked: Vec::new(),
            unstaged: vec![FileEntry {
                path: "a.txt".into(),
                mode: wagit_domain::types::EntryMode::Regular,
                old_path: None,
                kind: ChangeKind::Modified,
                hunks: Vec::new(),
            }],
            staged: Vec::new(),
            recent_commits: vec![DomainCommit {
                signature: None,
                sha: "abc1234".into(),
                summary: "a commit".into(),
                decoration: None,
                author: "Test".into(),
                date: 0,
                shortstat: None,
            }],
            stashes: Vec::new(),
            recent_commits_heading: "Recent commits".into(),
            unpushed_to_push_remote: Vec::new(),
            unpulled_from_push_remote: Vec::new(),
            unpulled_from_upstream: Vec::new(),
        };
        let mut fold = FoldState::seeded_for(&snapshot);
        fold.collapsed_sections.insert(SectionKind::Unstaged);

        let nodes = build_nodes(&snapshot, &fold);
        let rows = build_rows(&nodes, None, true, false);

        let unstaged_header = rows
            .iter()
            .find(|r| {
                matches!(
                    r,
                    Row::SectionHeader {
                        kind: SectionKind::Unstaged,
                        ..
                    }
                )
            })
            .unwrap();
        assert!(matches!(
            unstaged_header,
            Row::SectionHeader {
                expanded: false,
                ..
            }
        ));

        // RecentCommits is expanded and, being the last section, has no
        // trailing Spacer at all - the case the lookahead's "end of list"
        // branch exists for.
        let commits_header = rows
            .iter()
            .find(|r| {
                matches!(
                    r,
                    Row::SectionHeader {
                        kind: SectionKind::RecentCommits,
                        ..
                    }
                )
            })
            .unwrap();
        assert!(matches!(
            commits_header,
            Row::SectionHeader { expanded: true, .. }
        ));
        assert!(
            matches!(rows.last(), Some(Row::Commit { .. })),
            "RecentCommits is the last section, no trailing row"
        );
    }

    /// A section whose first child is its own `(diffstat)` heading is
    /// **expanded**, not collapsed (#107).
    ///
    /// `section_is_expanded` infers fold state by lookahead - "header
    /// followed by `Spacer`/another header == collapsed" - which was
    /// sound while a `SectionHeader` could only ever be the *next*
    /// section. A stash buffer with `--stat` on now draws each section's
    /// diffstat as a header directly under the section heading, so the
    /// lookahead read every expanded stash section as collapsed and drew
    /// the folded marker over a fully shown body.
    #[test]
    fn a_section_headed_by_its_own_diffstat_reads_as_expanded() {
        let nodes = vec![
            Node::SectionHeader {
                title: "Unstaged".into(),
                kind: SectionKind::Unstaged,
            },
            Node::SectionHeader {
                title: "1 file changed, 1 insertion(+)".into(),
                kind: SectionKind::DiffStat,
            },
            Node::DiffStatFile {
                path: "f.txt".into(),
                added: 1,
                removed: 0,
            },
            Node::Spacer,
            Node::File {
                path: "f.txt".into(),
                kind: wagit_domain::types::ChangeKind::Modified,
                old_path: None,
                merge_status: None,
                foldable: true,
            },
            Node::Spacer,
        ];
        let rows = build_rows(&nodes, None, true, false);
        let Row::SectionHeader { expanded, .. } = &rows[0] else {
            panic!("the first row is the section heading");
        };
        assert!(
            *expanded,
            "its body is on screen - the diffstat heading is content, \
             not the next section"
        );
    }

    /// A genuinely collapsed section still reads as collapsed - the
    /// control, without which the fix above could just return `true`.
    #[test]
    fn a_collapsed_section_still_reads_as_collapsed() {
        let nodes = vec![
            Node::SectionHeader {
                title: "Unstaged".into(),
                kind: SectionKind::Unstaged,
            },
            Node::Spacer,
            Node::SectionHeader {
                title: "Staged".into(),
                kind: SectionKind::Staged,
            },
            Node::Spacer,
        ];
        let rows = build_rows(&nodes, None, true, false);
        let Row::SectionHeader { expanded, .. } = &rows[0] else {
            panic!("the first row is the section heading");
        };
        assert!(!*expanded, "nothing follows it but a Spacer");
    }

    /// The diffstat heading draws its **own** marker, and #107 gave it a
    /// fold key (`FoldState::collapsed_stash_diffstats`) without ever
    /// asserting what it renders as.
    ///
    /// It comes out right, and by a mechanism one line away from the
    /// carve-out above: `diffstat_nodes` pushes its `Spacer`
    /// *unconditionally*, so a collapsed diffstat is `[header, Spacer]`
    /// and the ordinary `Some(Node::Spacer) => false` arm fires. A review
    /// read the carve-out alone and concluded the opposite - that the
    /// heading would see the `File` rows below it and draw the expanded
    /// marker over a hidden body. Both directions are pinned here so the
    /// question is answered by a test rather than by re-reading the
    /// emitter, and so that dropping that `Spacer` fails loudly.
    #[test]
    fn a_collapsed_diffstat_heading_draws_the_folded_marker() {
        let collapsed = vec![
            Node::SectionHeader {
                title: "Unstaged".into(),
                kind: SectionKind::Unstaged,
            },
            Node::SectionHeader {
                title: "1 file changed, 1 insertion(+)".into(),
                kind: SectionKind::DiffStat,
            },
            // `diffstat_nodes` emits this whether folded or not; the
            // `DiffStatFile` rows are what folding removes.
            Node::Spacer,
            Node::File {
                path: "f.txt".into(),
                kind: wagit_domain::types::ChangeKind::Modified,
                old_path: None,
                merge_status: None,
                foldable: true,
            },
            Node::Spacer,
        ];
        let rows = build_rows(&collapsed, None, true, false);
        let Row::SectionHeader { expanded, .. } = &rows[1] else {
            panic!("the second row is the diffstat heading");
        };
        assert!(
            !*expanded,
            "its own body is hidden - the `File` rows below belong to the \
             section, not to the diffstat"
        );
    }

    /// The other direction, and the control: with its `DiffStatFile` rows
    /// present the same heading reads as expanded. Without this, the test
    /// above passes against a `section_is_expanded` that simply returns
    /// `false` for every `DiffStat` heading.
    #[test]
    fn an_expanded_diffstat_heading_draws_the_open_marker() {
        let expanded_nodes = vec![
            Node::SectionHeader {
                title: "Unstaged".into(),
                kind: SectionKind::Unstaged,
            },
            Node::SectionHeader {
                title: "1 file changed, 1 insertion(+)".into(),
                kind: SectionKind::DiffStat,
            },
            Node::DiffStatFile {
                path: "f.txt".into(),
                added: 1,
                removed: 0,
            },
            Node::Spacer,
        ];
        let rows = build_rows(&expanded_nodes, None, true, false);
        let Row::SectionHeader { expanded, .. } = &rows[1] else {
            panic!("the second row is the diffstat heading");
        };
        assert!(*expanded, "its `DiffStatFile` rows are on screen");
    }

    /// Each diffstat block scales its bars by **its own** widest file
    /// (#107).
    ///
    /// git computes the bar widths within one `--stat` invocation, and
    /// magit runs three separate ones in a stash buffer - one per
    /// section. `widest_stat` scanned the whole node list on the stated
    /// assumption that "a buffer has at most one stat block", so the
    /// Staged and Untracked blocks were scaled by the Unstaged block's
    /// widest file and drew bars far shorter than git's.
    #[test]
    fn each_diffstat_block_scales_by_its_own_widest_file() {
        let nodes = vec![
            Node::SectionHeader {
                title: "Unstaged".into(),
                kind: SectionKind::Unstaged,
            },
            Node::SectionHeader {
                title: "1 file changed, 40 insertions(+)".into(),
                kind: SectionKind::DiffStat,
            },
            Node::DiffStatFile {
                path: "big.txt".into(),
                added: 40,
                removed: 0,
            },
            Node::Spacer,
            Node::SectionHeader {
                title: "Staged".into(),
                kind: SectionKind::Staged,
            },
            Node::SectionHeader {
                title: "1 file changed, 2 insertions(+)".into(),
                kind: SectionKind::DiffStat,
            },
            Node::DiffStatFile {
                path: "small.txt".into(),
                added: 2,
                removed: 0,
            },
            Node::Spacer,
        ];
        let rows = build_rows(&nodes, None, true, false);
        let widths: Vec<usize> = rows
            .iter()
            .filter_map(|r| match r {
                Row::DiffStatFile { widest, .. } => Some(*widest),
                _ => None,
            })
            .collect();
        assert_eq!(
            widths,
            vec![40, 2],
            "the second block is scaled by its own 2, not by the first \
             block's 40"
        );
    }

    /// #179: token colour reaches the rows only when asked for, and only
    /// for a language we know - the control is the same nodes with it off.
    #[test]
    fn syntax_colour_is_built_only_when_enabled_and_known() {
        let nodes = vec![
            diff_line("a.rs", 0, LineKind::Add, "fn main() {}"),
            diff_line("a.txt", 1, LineKind::Add, "fn main() {}"),
        ];
        let count = |rows: &[Row]| -> Vec<usize> {
            rows.iter()
                .filter_map(|r| match r {
                    Row::DiffLine { syntax, .. } => Some(syntax.len()),
                    _ => None,
                })
                .collect()
        };
        let off = build_rows(&nodes, None, false, false);
        assert_eq!(count(&off), vec![0, 0]);
        let on = build_rows(&nodes, None, false, true);
        let c = count(&on);
        assert!(c[0] > 0, "a .rs line is coloured");
        assert_eq!(c[1], 0, "an unknown extension stays plain");
    }
}
