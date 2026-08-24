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
    },
    Hunk {
        path: String,
        hunk_index: usize,
        header: String,
        highlighted: bool,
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
        /// The lanes drawn between the hash and the summary, verbatim.
        /// Empty in the status buffer, which magit builds without
        /// `--graph`.
        graph: String,
    },
    /// A `--graph` fork/join line. `pad` is the indent that lines its
    /// lanes up under the commit rows: magit inserts `(1+ abbrev)` spaces,
    /// one number for the whole buffer rather than per row, which is what
    /// `graph_pad` reproduces.
    GraphLine {
        graph: String,
        pad: usize,
    },
    Stash {
        index: u32,
        message: String,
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
    /// Magit's "(empty)" for a revision with no diff of its own.
    Empty,
    Spacer,
}

/// A `Node::SectionHeader` is "expanded" iff `build_nodes` actually emitted
/// its children - collapsed sections still get a header (so folding it
/// again works), immediately followed by either nothing (the trailing
/// RecentCommits section, which has no closing `Spacer`) or a `Spacer`
/// (every other section, which always pushes one whether expanded or not).
/// So: header followed by real content == expanded, header followed by
/// `Spacer`/end-of-list/another header == collapsed.
fn section_is_expanded(nodes: &[Node], header_index: usize) -> bool {
    matches!(nodes.get(header_index + 1), Some(n) if !matches!(n, Node::Spacer | Node::SectionHeader { .. }))
}

/// The largest `added + removed` among the buffer's diffstat rows - the
/// denominator git scales its bars by. A buffer has at most one stat block,
/// so scanning the whole node list is the same as scanning that block.
fn widest_stat(nodes: &[Node]) -> usize {
    nodes
        .iter()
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
pub fn build_rows(nodes: &[Node], highlighted: HighlightedHunk<'_>, refine: bool) -> Vec<Row> {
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
                ..
            } => {
                rows.push(Row::Ref {
                    kind: *kind,
                    name: name.clone(),
                    focus: *focus,
                    focus_width: *focus_width,
                    ahead: *ahead,
                    behind: *behind,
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
            } => {
                rows.push(Row::File {
                    path: path.clone(),
                    kind: *kind,
                    old_path: old_path.clone(),
                });
                i += 1;
            }
            Node::Hunk {
                path,
                hunk_index,
                header,
            } => {
                let highlighted = highlighted == Some((path.as_str(), *hunk_index));
                rows.push(Row::Hunk {
                    path: path.clone(),
                    hunk_index: *hunk_index,
                    header: header.clone(),
                    highlighted,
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
                for ((kind, text, old_lineno, new_lineno), refine) in lines.into_iter().zip(refined)
                {
                    rows.push(Row::DiffLine {
                        kind,
                        text,
                        old_lineno,
                        new_lineno,
                        refine,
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
                graph,
            } => {
                rows.push(Row::Commit {
                    sha: sha.clone(),
                    summary: summary.clone(),
                    decoration: decoration.clone(),
                    author: author.clone(),
                    date: *date,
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
            Node::DiffStatFile {
                path,
                added,
                removed,
            } => {
                rows.push(Row::DiffStatFile {
                    path: path.clone(),
                    added: *added,
                    removed: *removed,
                    widest: widest_stat(nodes),
                });
                i += 1;
            }
            Node::Stash { index, message } => {
                rows.push(Row::Stash {
                    index: *index,
                    message: message.clone(),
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
            Node::RevisionField { label, value } => {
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

        let on = build_rows(&nodes, Some(("a.rs", 0)), true);
        let off = build_rows(&nodes, Some(("a.rs", 0)), false);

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
            },
            Node::Spacer,
        ];
        let rows = build_rows(&nodes, None, true);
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
        let rows = build_rows(&nodes, None, true);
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
        let rows = build_rows(&nodes, None, true);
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
                sha: "abc1234".into(),
                summary: "hi".into(),
                decoration: None,
                author: "Test".into(),
                date: 0,
                graph: String::new(),
            },
        ];
        let rows = build_rows(&nodes, None, true);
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
        let rows = build_rows(&nodes, None, true);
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
        let rows = build_rows(&nodes, None, true);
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
        assert_eq!(build_rows(&nodes, None, true).len(), 2);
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

        let rows = build_rows(&nodes, Some(("a.rs", 0)), true);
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
                header: "@@ -1 +1 @@".into(),
            },
            diff_line("a.rs", 0, LineKind::Add, "one"),
            Node::Hunk {
                path: "a.rs".into(),
                hunk_index: 1,
                header: "@@ -9 +9 @@".into(),
            },
            diff_line("a.rs", 1, LineKind::Add, "two"),
        ];

        let rows = build_rows(&nodes, Some(("a.rs", 0)), true);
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
                sha: "a4f06f2e51be".into(),
                summary: "Merge side".into(),
                decoration: None,
                author: "developer".into(),
                date: 0,
                graph: "*   ".into(),
            },
            Node::GraphLine {
                graph: "|\\  ".into(),
            },
        ];

        let rows = build_rows(&nodes, None, true);

        let Row::GraphLine { pad, .. } = &rows[1] else {
            panic!("expected a graph line, got {:?}", rows[1]);
        };
        assert_eq!(*pad, "a4f06f2e51be".len() + 1);
    }

    #[test]
    fn point_on_a_diff_line_highlights_its_enclosing_hunk() {
        let nodes = vec![
            Node::Hunk {
                path: "a.rs".into(),
                hunk_index: 3,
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
                sha: "abc1234".into(),
                summary: "a commit".into(),
                decoration: None,
                author: "Test".into(),
                date: 0,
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
        let rows = build_rows(&nodes, None, true);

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
}
