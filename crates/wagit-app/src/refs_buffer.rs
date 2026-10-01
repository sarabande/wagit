//! The refs buffer: magit's `magit-refs-mode`, opened by `y`.
//!
//! A fifth view over the same outline machinery, built exactly as
//! `magit-refs-sections-hook` orders it - local branches, then one section
//! per remote, then tags. It owns no git access; the read is
//! `GitService::list_refs`, and what arrives is already the answer.
//!
//! Two things here are magit's own arithmetic rather than obvious layout,
//! and both are reproduced rather than improved on:
//!
//! - **The primary column is sized across the whole buffer** by the widest
//!   *local* branch row, clamped to `magit-refs-primary-column-width`'s
//!   `(16 . 32)` - and remotes and tags then use that same width even
//!   though they were not measured for it (magit sets the variable
//!   buffer-locally in `magit-refs--format-local-branches`, which runs
//!   first). A remote branch longer than the width simply gets the
//!   one-space minimum.
//! - **`behind` is counted into the padding but printed after it**, so a
//!   branch behind its upstream pushes its own upstream name right by two
//!   columns. That is magit's row order (`… u:ahead PAD u:behind
//!   upstream …`) and it is what a real buffer shows.

use std::collections::HashMap;

use wagit_domain::types::{CherryCommit, RefArgs, RefCounts, RefKind, RefListing};
use wagit_view::node::{Node, RefFocus, SectionKind};

use crate::outline::{Context, FoldState, Outline};

/// Magit's `magit-refs-primary-column-width`, `(16 . 32)`: the minimum and
/// maximum the primary column is sized to.
const PRIMARY_MIN: usize = 16;
const PRIMARY_MAX: usize = 32;

/// `magit-refs-focus-column-width`, used only when the buffer shows commit
/// counts. Without them the column is one character - the `@`/`*` marker
/// and nothing else - which is what `magit-refs--format-focus-column`'s
/// `(if magit-refs-show-commit-count … 1)` says.
const FOCUS_WIDTH_WITH_COUNTS: usize = 5;

pub struct RefsBuffer {
    /// Magit's `magit-buffer-refs-upstream`: the ref every row is compared
    /// against, and the buffer's own header line. `"HEAD"` for `y y`, the
    /// current branch for `y c`, any other ref for `y o`.
    ///
    /// The query rather than the answer, kept beside the listing so `g` can
    /// run it again - the same split a diff buffer makes between its
    /// `DiffQuery` and its `DiffSubject`.
    pub focus: String,
    /// `magit-refs-show-commit-count`, which `r` sets. Buffer-local in
    /// magit (`setq-local`), and here too - part of the query, so a `g`
    /// re-read keeps it.
    pub counts: RefCounts,
    /// The `y` popup's six arguments this buffer was read with - magit's
    /// buffer-local `magit-buffer-refs-args`. Part of the query, so `g`
    /// re-runs with them and `y` opened *here* arrives holding them.
    pub args: RefArgs,
    pub listing: RefListing,
    /// Cherry commits per ref, by full refname, fetched the first time a
    /// row is expanded. Magit's washer runs once per section for the same
    /// reason: `git cherry` is a comparison per ref, not something to redo
    /// on every frame.
    pub cherries: HashMap<String, Vec<CherryCommit>>,
    /// `magit--right-margin-config` for this buffer.
    ///
    /// `magit-refs-margin`, whose `INIT` ships **nil** - the one margin of
    /// the seven that starts hidden, so `L` is how you get one here.
    pub margin: crate::margin::MarginState,
    pub outline: Outline,
}

impl RefsBuffer {
    pub fn open(focus: String, counts: RefCounts, args: RefArgs, listing: RefListing) -> Self {
        let mut buffer = RefsBuffer {
            focus,
            counts,
            args,
            listing,
            cherries: HashMap::new(),
            margin: crate::margin::MarginState::refs(),
            outline: Outline::empty(),
        };
        buffer.rebuild();
        buffer.outline.select(0);
        buffer
    }

    pub fn rebuild(&mut self) {
        let RefsBuffer {
            focus,
            counts,
            listing,
            cherries,
            outline,
            ..
        } = self;
        outline.rebuild(&Context::Refs {
            listing,
            focus,
            counts: *counts,
            cherries,
        });
    }
}

/// `"1>"` when ahead, `"<1"` when behind - magit's `u:ahead`/`u:behind`,
/// with `magit-refs-pad-commit-counts` left at its default `nil`, which is
/// why they sit flush against the name rather than being spaced off it.
fn ahead_mark(ahead: u32) -> String {
    if ahead == 0 {
        String::new()
    } else {
        format!("{ahead}>")
    }
}

fn behind_mark(behind: u32) -> String {
    if behind == 0 {
        String::new()
    } else {
        format!("<{behind}")
    }
}

/// Magit renders a branchless HEAD row as `(detached)`; the name is empty
/// in the row model, so the width arithmetic has to use the rendered text.
fn shown_name(name: &Option<String>) -> &str {
    match name {
        Some(name) => name.as_str(),
        None => "(detached)",
    }
}

/// The primary column's width: the widest local branch row plus one,
/// clamped to `(16 . 32)`. Remote branches and tags do not widen it -
/// magit measures only the local ones, and says so in
/// `magit-refs-primary-column-width`'s own docstring.
fn primary_width(listing: &RefListing) -> usize {
    let widest = listing
        .locals
        .iter()
        .map(|local| {
            1 + shown_name(&local.name).chars().count()
                + ahead_mark(local.ahead).chars().count()
                + behind_mark(local.behind).chars().count()
        })
        .max()
        .unwrap_or(0);
    widest.clamp(PRIMARY_MIN, PRIMARY_MAX)
}

fn pad_for(width: usize, occupied: usize) -> usize {
    width.saturating_sub(occupied).max(1)
}

/// Magit's `magit-refs--format-focus-column`, minus the formatting: the
/// row *is* the focus, or it carries a count against it, or it has nothing
/// to show.
///
/// The marker takes precedence over the count, which is why magit never
/// prints `=` on the focused row even though it is trivially level with
/// itself.
fn focus_of(is_focus: bool, focus: &str, count: Option<(u32, u32)>) -> RefFocus {
    if is_focus {
        return RefFocus::Marked {
            head: focus == "HEAD",
        };
    }
    match count {
        Some((ahead, behind)) => RefFocus::Count { ahead, behind },
        None => RefFocus::Blank,
    }
}

/// One ref row, plus its cherry commits when it is expanded.
///
/// Magit indents the cherries by `(1- magit-refs-focus-column-width)` when
/// the buffer shows counts and not at all when it does not
/// (`magit-log-wash-rev`'s cherry branch), which is why `indent` is
/// computed from the same buffer-wide decision as `focus_width`.
fn ref_rows(
    row: Node,
    id: &str,
    expanded: bool,
    cherries: &HashMap<String, Vec<CherryCommit>>,
) -> Vec<Node> {
    let indent = match &row {
        Node::Ref { focus_width, .. } if *focus_width > 1 => focus_width - 1,
        _ => 0,
    };
    let mut out = vec![row];
    if expanded {
        out.extend(
            cherries
                .get(id)
                .into_iter()
                .flatten()
                .map(|cherry| Node::Cherry {
                    equivalent: cherry.equivalent,
                    sha: cherry.sha.clone(),
                    summary: cherry.summary.clone(),
                    indent,
                    // Carried but not drawn: `magit-refs-margin`'s INIT is
                    // nil, so this buffer shows no margin at all.
                    author: cherry.author.clone(),
                    date: cherry.date,
                }),
        );
    }
    out
}

pub fn build_refs_nodes(
    listing: &RefListing,
    focus: &str,
    counts: RefCounts,
    cherries: &HashMap<String, Vec<CherryCommit>>,
    fold: &FoldState,
) -> Vec<Node> {
    let width = primary_width(listing);
    // One number for the whole buffer, not per row: a tag under
    // `branch`-only verbosity still reserves the wide column.
    let focus_width = if counts == RefCounts::Off {
        1
    } else {
        FOCUS_WIDTH_WITH_COUNTS
    };
    let mut nodes = Vec::new();

    // Local branches. Magit inserts this section unconditionally, so it is
    // here even when a detached HEAD is all there is to show.
    section(
        &mut nodes,
        fold,
        SectionKind::LocalBranches,
        format!("Branches ({})", listing.locals.len()),
        listing.locals.iter().flat_map(|local| {
            let name = shown_name(&local.name);
            let ahead = ahead_mark(local.ahead);
            let behind = behind_mark(local.behind);
            // The detached-HEAD row is not a ref, so it has no id, folds
            // nowhere and has no cherries to fetch.
            let id = local
                .name
                .as_ref()
                .map(|n| format!("refs/heads/{n}"))
                .unwrap_or_default();
            let row = Node::Ref {
                kind: RefKind::Local,
                name: local.name.clone().unwrap_or_default(),
                id: id.clone(),
                focus: focus_of(
                    // Comparing against HEAD marks the checked-out branch;
                    // comparing against a named ref marks that ref.
                    (local.is_head && focus == "HEAD") || local.name.as_deref() == Some(focus),
                    focus,
                    local.focus_count,
                ),
                focus_width,
                ahead: local.ahead,
                behind: local.behind,
                upstream: local.upstream.clone(),
                upstream_gone: local.upstream_gone,
                summary: local.summary.clone(),
                sha: local.tip.clone(),
                pad: pad_for(
                    width,
                    name.chars().count() + ahead.chars().count() + behind.chars().count(),
                ),
                margin: local.margin.clone(),
            };
            ref_rows(row, &id, fold.expanded_refs.contains(&id), cherries)
        }),
    );

    for (index, remote) in listing.remotes.iter().enumerate() {
        // Magit's heading is written `Remote <name> (<url>):`, and
        // `magit-insert-child-count` swaps the colon for the count - but
        // only when there are children. A remote with nothing fetched yet
        // therefore keeps its colon, which is what a real buffer shows.
        let title = if remote.branches.is_empty() {
            format!("Remote {} ({}):", remote.name, remote.url)
        } else {
            format!(
                "Remote {} ({}) ({})",
                remote.name,
                remote.url,
                remote.branches.len()
            )
        };
        section(
            &mut nodes,
            fold,
            SectionKind::RemoteBranches(index),
            title,
            remote.branches.iter().flat_map(|branch| {
                let id = format!("refs/remotes/{}/{}", remote.name, branch.name);
                let row = Node::Ref {
                    kind: RefKind::Remote,
                    id: id.clone(),
                    focus: focus_of(
                        // The focus is a full ref name, so a remote row is
                        // compared with its prefix put back on - the prefix is
                        // stripped for display only.
                        format!("{}/{}", remote.name, branch.name) == focus,
                        focus,
                        branch.focus_count,
                    ),
                    focus_width,
                    ahead: 0,
                    behind: 0,
                    upstream: None,
                    upstream_gone: false,
                    summary: branch.summary.clone(),
                    sha: branch.tip.clone(),
                    pad: pad_for(width, branch.name.chars().count()),
                    name: branch.name.clone(),
                    margin: branch.margin.clone(),
                };
                ref_rows(row, &id, fold.expanded_refs.contains(&id), cherries)
            }),
        );
    }

    // Magit guards this section on there being any tags at all, unlike the
    // other two.
    if !listing.tags.is_empty() {
        section(
            &mut nodes,
            fold,
            SectionKind::Tags,
            format!("Tags ({})", listing.tags.len()),
            listing.tags.iter().flat_map(|tag| {
                let id = format!("refs/tags/{}", tag.name);
                let row = Node::Ref {
                    kind: RefKind::Tag,
                    id: id.clone(),
                    focus: focus_of(tag.name == focus, focus, tag.focus_count),
                    focus_width,
                    ahead: 0,
                    behind: 0,
                    upstream: None,
                    upstream_gone: false,
                    summary: tag.message.clone(),
                    sha: tag.tip.clone(),
                    pad: pad_for(width, tag.name.chars().count()),
                    name: tag.name.clone(),
                    margin: tag.margin.clone(),
                };
                ref_rows(row, &id, fold.expanded_refs.contains(&id), cherries)
            }),
        );
    }

    // Every section trails a Spacer; the last one is dropped, as
    // `build_nodes` does for the status buffer.
    if matches!(nodes.last(), Some(Node::Spacer)) {
        nodes.pop();
    }
    nodes
}

fn section(
    nodes: &mut Vec<Node>,
    fold: &FoldState,
    kind: SectionKind,
    title: String,
    rows: impl Iterator<Item = Node>,
) {
    nodes.push(Node::SectionHeader { title, kind });
    if !fold.collapsed_sections.contains(&kind) {
        nodes.extend(rows);
    }
    nodes.push(Node::Spacer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use wagit_domain::types::{LocalRef, RemoteRef, RemoteRefs, TagRef};

    fn local(name: &str, is_head: bool) -> LocalRef {
        LocalRef {
            name: Some(name.into()),
            is_head,
            upstream: None,
            upstream_gone: false,
            ahead: 0,
            behind: 0,
            summary: format!("{name} tip"),
            tip: format!("{name}-sha"),
            focus_count: None,
            margin: None,
        }
    }

    fn rows(listing: &RefListing, focus: &str) -> Vec<Node> {
        build_refs_nodes(
            listing,
            focus,
            RefCounts::Off,
            &HashMap::new(),
            &FoldState::empty(),
        )
    }

    fn pads(nodes: &[Node]) -> Vec<usize> {
        nodes
            .iter()
            .filter_map(|node| match node {
                Node::Ref { pad, .. } => Some(*pad),
                _ => None,
            })
            .collect()
    }

    /// The column is 16 wide until a local branch needs more, and then it
    /// is that branch's own width plus one - magit's `(1+ (length …))`.
    #[test]
    fn the_primary_column_is_sized_by_the_widest_local_branch() {
        let narrow = RefListing {
            locals: vec![local("main", true)],
            ..RefListing::default()
        };
        assert_eq!(pads(&rows(&narrow, "HEAD")), vec![16 - 4]);

        let wide = RefListing {
            locals: vec![local("main", true), local("feature/widgets", false)],
            ..RefListing::default()
        };
        // 1 + 15 = 16, which does not beat the minimum; one more character
        // does.
        assert_eq!(pads(&rows(&wide, "HEAD")), vec![16 - 4, 1]);

        let wider = RefListing {
            locals: vec![local("main", true), local("feature/widgetry", false)],
            ..RefListing::default()
        };
        assert_eq!(pads(&rows(&wider, "HEAD")), vec![17 - 4, 1]);
    }

    /// Magit counts `ahead`/`behind` into the padding even though `behind`
    /// is printed after it, and clamps the result at one space.
    #[test]
    fn the_counts_beside_a_branch_eat_into_its_padding() {
        let listing = RefListing {
            locals: vec![LocalRef {
                ahead: 1,
                behind: 2,
                upstream: Some("origin/main".into()),
                ..local("main", true)
            }],
            ..RefListing::default()
        };
        // "main" + "1>" + "<2" is 8 columns of a 16-wide primary column.
        assert_eq!(pads(&rows(&listing, "HEAD")), vec![8]);
    }

    /// Remote branches and tags reuse the width the *local* branches
    /// decided, and are never measured for it themselves.
    #[test]
    fn remotes_and_tags_reuse_the_width_local_branches_set() {
        let listing = RefListing {
            locals: vec![local("main", true)],
            remotes: vec![RemoteRefs {
                name: "origin".into(),
                url: "/tmp/remote".into(),
                branches: vec![RemoteRef {
                    name: "a-very-long-remote-branch".into(),
                    is_head: false,
                    summary: "tip".into(),
                    tip: "remote-sha".into(),
                    focus_count: None,
                    margin: None,
                }],
            }],
            tags: vec![TagRef {
                name: "v1".into(),
                message: "release".into(),
                tip: "tag-sha".into(),
                focus_count: None,
                margin: None,
            }],
        };
        assert_eq!(
            pads(&rows(&listing, "HEAD")),
            vec![12, 1, 14],
            "16 - 4 for main, the minimum for the over-long remote, 16 - 2 for the tag"
        );
    }

    /// Comparing against `HEAD` marks the checked-out branch; comparing
    /// against a named ref marks whichever row *is* that ref, in any of the
    /// three sections.
    #[test]
    fn the_focus_marker_follows_what_the_buffer_was_opened_on() {
        let listing = RefListing {
            locals: vec![local("main", true), local("topic", false)],
            tags: vec![TagRef {
                name: "v1".into(),
                message: "release".into(),
                tip: "tag-sha".into(),
                focus_count: None,
                margin: None,
            }],
            ..RefListing::default()
        };
        let focused = |focus: &str| {
            rows(&listing, focus)
                .into_iter()
                .filter_map(|node| match node {
                    Node::Ref { name, focus, .. } => {
                        matches!(focus, RefFocus::Marked { .. }).then_some(name)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(focused("HEAD"), vec!["main".to_string()]);
        assert_eq!(focused("topic"), vec!["topic".to_string()]);
        assert_eq!(focused("v1"), vec!["v1".to_string()]);
    }

    /// A remote with nothing fetched keeps magit's trailing colon, because
    /// `magit-insert-child-count` only substitutes the count when there are
    /// children to count.
    #[test]
    fn an_empty_remote_section_keeps_its_colon_instead_of_a_count() {
        let listing = RefListing {
            locals: vec![local("main", true)],
            remotes: vec![RemoteRefs {
                name: "origin".into(),
                url: "/tmp/remote".into(),
                branches: Vec::new(),
            }],
            ..RefListing::default()
        };
        let titles: Vec<_> = rows(&listing, "HEAD")
            .into_iter()
            .filter_map(|node| match node {
                Node::SectionHeader { title, .. } => Some(title),
                _ => None,
            })
            .collect();
        assert_eq!(titles, vec!["Branches (1)", "Remote origin (/tmp/remote):"]);
    }

    /// Magit guards only the tags section on being non-empty; there is no
    /// `Tags (0)` heading.
    #[test]
    fn a_repository_with_no_tags_has_no_tags_section() {
        let listing = RefListing {
            locals: vec![local("main", true)],
            ..RefListing::default()
        };
        assert!(!rows(&listing, "HEAD").iter().any(|node| matches!(
            node,
            Node::SectionHeader {
                kind: SectionKind::Tags,
                ..
            }
        )));
    }

    /// Each remote folds on its own. `collapsed_sections` keys by
    /// `SectionKind`, so the variant carries which remote it is - the refs
    /// buffer is the only place one kind of section repeats.
    #[test]
    fn folding_one_remote_leaves_the_next_one_open() {
        let remote = |name: &str| RemoteRefs {
            name: name.into(),
            url: format!("/tmp/{name}"),
            branches: vec![RemoteRef {
                name: "main".into(),
                is_head: true,
                summary: "tip".into(),
                tip: "remote-sha".into(),
                focus_count: None,
                margin: None,
            }],
        };
        let listing = RefListing {
            locals: vec![local("main", true)],
            remotes: vec![remote("origin"), remote("github")],
            ..RefListing::default()
        };
        let mut fold = FoldState::empty();
        fold.collapsed_sections
            .insert(SectionKind::RemoteBranches(0));
        let nodes = build_refs_nodes(&listing, "HEAD", RefCounts::Off, &HashMap::new(), &fold);
        assert_eq!(
            pads(&nodes).len(),
            2,
            "the local branch and the second remote's, not the first remote's: {nodes:?}"
        );
    }
}
