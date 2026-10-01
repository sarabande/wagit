//! The status buffer's outline: the flattened row list, where the cursor
//! is, and what's folded.
//!
//! Split out of `App` because none of it needs git. `Outline` owns only
//! rows, cursor, fold state and viewport height, so cursor motion and
//! folding are testable against a hand-built `RepoSnapshot` with no
//! repository, no `GitService`, and no terminal - see `tests/outline.rs`.
//!
//! The few operations that *do* need to know more about the repo than the
//! rows carry (sibling grouping and folding both need to know which
//! working-tree section a path is in) take an explicit [`Context`] rather
//! than reaching back into `App`.

mod build;
#[cfg(test)]
pub(crate) mod fixture;
mod navigate;

pub(crate) use build::diff_line_nodes;
pub use build::{
    FileFold, FoldState, HunkFold, build_file_nodes, build_log_nodes, build_nodes,
    build_process_nodes,
};

use wagit_domain::types::{LogEntry, RepoSnapshot};

use wagit_view::node::{Node, SectionKind};

/// What the outline needs from the rest of the session to interpret its own
/// rows, and to rebuild them.
///
/// One variant per buffer, because wagit's buffers share a row vocabulary
/// exactly as magit's do: status, log, `$` process and a revision all
/// answer to `magit-section`'s navigation and folding, and differ only in
/// where their rows come from. Keeping this a closed enum rather than a
/// trait says that out loud - a buffer is a known kind of thing here, not
/// an extension point.
///
/// `Node::File`/`Node::Hunk` don't record which section they came from;
/// that's reconstructed here by looking the path up.
pub enum Context<'a> {
    Status {
        snapshot: &'a RepoSnapshot,
    },
    /// The `$` process buffer.
    Process {
        entries: &'a [wagit_domain::types::ProcessEntry],
    },
    /// `l s`'s output buffer - `git shortlog`'s text and nothing else.
    ///
    /// **The one buffer here that is not a section outline.**
    /// `magit-git-shortlog` creates `*magit-shortlog*`, erases it, inserts
    /// the command's raw output and switches to it: no sections, no
    /// washer, no keymap of its own. So the rows are `Node::Output`, the
    /// same non-section row a process entry's output lines use.
    Shortlog {
        lines: &'a [String],
    },
    /// A diff, in either shape magit gives it: a plain one (worktree,
    /// index, a range) or a commit in full. One variant, because magit has
    /// one widget - `magit-revision-mode` derives from `magit-diff-mode`.
    Diff {
        subject: &'a crate::diff_buffer::DiffSubject,
        /// `-s --stat`, which decides whether the buffer opens with a
        /// diffstat. A *presentation* argument rather than part of the
        /// read - the entries are the same either way - so it arrives
        /// beside the subject rather than inside it.
        stat: bool,
    },
    Log {
        entries: &'a [LogEntry],
        /// `-n`'s current value, for the "Type + to show more history"
        /// row (#164) - `None` is unlimited, which never shows it.
        limit: Option<usize>,
    },
    /// A reflog buffer (`l r`/`l O`/`l H`). No fold state of its own: the
    /// buffer is a flat list of commit rows with no section to collapse.
    Reflog {
        entries: &'a [wagit_domain::types::ReflogEntry],
        /// The reflog's own `-n` - the same row `Context::Log` above
        /// carries this for, `magit--insert-log` reaching both from one
        /// function (#164).
        limit: Option<usize>,
    },
    /// The refs buffer (`y`). `focus` is the ref every row is compared
    /// against, which decides only which row wears magit's focus marker -
    /// it is not part of the listing, being the query rather than the
    /// answer.
    Refs {
        listing: &'a wagit_domain::types::RefListing,
        focus: &'a str,
        /// Which refs carry a count in the focus column, which decides how
        /// wide that column is for the *whole* buffer - not derivable from
        /// the listing, since `Branches` verbosity leaves tags uncounted
        /// while still reserving their column.
        counts: wagit_domain::types::RefCounts,
        /// Cherry commits per ref, fetched when a row is first expanded -
        /// the body of a ref section, which magit likewise inserts through
        /// a washer that runs once.
        cherries: &'a std::collections::HashMap<String, Vec<wagit_domain::types::CherryCommit>>,
    },
    /// The cherry buffer (`Y`).
    Cherry {
        listing: &'a wagit_domain::types::CherryListing,
    },
    /// The stashes buffer (`z l`). Like the reflog buffer it has no fold
    /// state: its one heading belongs to the buffer rather than to a row,
    /// and magit refuses to fold the root section that carries it.
    Stashes {
        stashes: &'a [wagit_domain::types::Stash],
    },
    /// The modules-list buffer (`o l`). A flat `tabulated-list-mode`
    /// listing - no sections, no fold state, like the reflog/stashes
    /// buffers.
    Submodules {
        entries: &'a [wagit_domain::types::SubmoduleListEntry],
    },
}

impl Context<'_> {
    fn build(&self, fold: &FoldState) -> Vec<Node> {
        match self {
            Context::Status { snapshot } => build_nodes(snapshot, fold),
            Context::Log { entries, limit } => build_log_nodes(entries, *limit, fold),
            Context::Process { entries } => build_process_nodes(entries, fold),
            Context::Shortlog { lines } => lines
                .iter()
                .map(|line| Node::Output { text: line.clone() })
                .collect(),
            Context::Diff { subject, stat } => {
                crate::diff_buffer::build_diff_nodes(subject, *stat, fold)
            }
            Context::Refs {
                listing,
                focus,
                counts,
                cherries,
            } => crate::refs_buffer::build_refs_nodes(listing, focus, *counts, cherries, fold),
            Context::Cherry { listing } => crate::cherry_buffer::build_cherry_nodes(listing, fold),
            Context::Reflog { entries, limit } => {
                crate::reflog_buffer::build_reflog_nodes(entries, *limit)
            }
            Context::Stashes { stashes } => build::stash_nodes(stashes),
            Context::Submodules { entries } => build::submodule_nodes(entries),
        }
    }

    /// A log commit's structured diff, by sha - `None` outside the log
    /// buffer, and `Some(&[])` for a log commit that has no diff to fold
    /// (every commit under `--graph` on, or when `-p` was never
    /// requested). Distinguishing those two is the point: `Outline::
    /// toggle`'s `Node::Commit` arm cannot tell "this sha exists here but
    /// carries nothing" from "there is nothing to look up at all" by
    /// checking the *current* node list alone, since a folded commit's
    /// children aren't there to inspect either way.
    fn log_commit_diff(&self, sha: &str) -> Option<&[wagit_domain::types::FileEntry]> {
        let Context::Log { entries, .. } = self else {
            return None;
        };
        entries.iter().find_map(|entry| match entry {
            LogEntry::Commit { commit, diff, .. } if commit.sha == sha => Some(diff.as_slice()),
            _ => None,
        })
    }

    /// A log commit's diffstat, by sha (#89) - `log_commit_diff`'s own
    /// shape and for the identical reason: `Outline::toggle`'s
    /// `Node::Commit` arm needs to tell "this commit has nothing to fold"
    /// from "there is nothing here to look up" without reading the
    /// current node list, since a folded commit's children aren't in it
    /// either way.
    fn log_commit_diffstat(&self, sha: &str) -> Option<&[(String, usize, usize)]> {
        let Context::Log { entries, .. } = self else {
            return None;
        };
        entries.iter().find_map(|entry| match entry {
            LogEntry::Commit {
                commit, diffstat, ..
            } if commit.sha == sha => Some(diffstat.as_slice()),
            _ => None,
        })
    }

    /// Every working-tree file whose hunks `toggle_all` can fold. Empty in
    /// the log buffer, which has none.
    /// Every file row that can be folded, as the `(section, path)` key
    /// `FoldState::collapsed_files` is keyed by - not a bare path. One
    /// path is routinely in two sections at once, so the section half is
    /// what keeps their fold state apart.
    fn foldable_files(&self) -> Vec<crate::outline::FileFold> {
        match self {
            Context::Status { snapshot, .. } => snapshot
                .unstaged
                .iter()
                .map(|entry| (Some(SectionKind::Unstaged), entry.path.clone()))
                .chain(
                    snapshot
                        .staged
                        .iter()
                        .map(|entry| (Some(SectionKind::Staged), entry.path.clone())),
                )
                .collect(),
            // A revision or plain diff buffer's files sit at the buffer
            // root with no enclosing section; a stash's are under the same
            // three section headings the status buffer uses, and collide
            // across them exactly as the working tree's do.
            Context::Diff { subject, .. } => subject.foldable_files(),
            Context::Log { .. }
            | Context::Process { .. }
            | Context::Shortlog { .. }
            | Context::Refs { .. }
            | Context::Cherry { .. }
            | Context::Reflog { .. }
            | Context::Stashes { .. }
            | Context::Submodules { .. } => Vec::new(),
        }
    }
}

pub struct Outline {
    fold: FoldState,
    nodes: Vec<Node>,
    selected: Option<usize>,
    /// Emacs' mark, for `magit-region-sections` (#125). `None` is "no
    /// region", which is what makes every region-aware command fall back
    /// to the row at point.
    ///
    /// **Cleared by `rebuild`**, deliberately, where `selected` is
    /// restored by identity (ADR 0008). A mark is a *pair* with point, and
    /// half a pair surviving a refresh is worse than neither: the rows it
    /// spans can have changed underneath it, so a stale mark would silently
    /// widen or narrow what the next `s`/`u` acts on.
    mark: Option<usize>,
    /// Rows visible in the list area on the last render - the page size for
    /// `move_page`. Updated every frame, so it tracks live terminal
    /// resizes; `move_page` before the first render (never happens in
    /// practice, since `run()` always draws before reading a key) would
    /// no-op with 0.
    list_height: u16,
}

impl Outline {
    pub fn new(snapshot: &RepoSnapshot) -> Self {
        let fold = FoldState::seeded_for(snapshot);
        let nodes = build_nodes(snapshot, &fold);
        let selected = if nodes.is_empty() { None } else { Some(0) };
        Outline {
            fold,
            nodes,
            selected,
            mark: None,
            list_height: 0,
        }
    }

    /// An outline with no rows yet - the log buffer's starting point, since
    /// its commits are fetched when it is opened rather than at startup.
    pub fn empty() -> Self {
        Outline {
            fold: FoldState::empty(),
            nodes: Vec::new(),
            selected: None,
            mark: None,
            list_height: 0,
        }
    }

    /// Rebuilds the row list from scratch (immediate-mode: never patched in
    /// place) and clamps the cursor, which may now point past the end.
    /// Rebuilds the rows and **puts point back on the row it was on**,
    /// found by identity rather than by row number.
    ///
    /// This is magit's own rule, and the reason it is here rather than at
    /// the call sites: `magit-section-goto-successor--same` records the
    /// section point was in and finds *that* section in the new tree, and
    /// the absolute buffer position is never what is restored. Every path
    /// that rebuilds - a refresh, a fold, a level command, a background
    /// job reporting - gets that for free, which is 44 call sites none of
    /// which had to change. See `docs/adr/0008`.
    ///
    /// A caller that means to move point somewhere else still wins: it
    /// simply selects after calling this, as `show_level_at` does when it
    /// lands on the section it collapsed.
    ///
    /// **When the row is gone this clamps**, which is a placeholder rather
    /// than an answer - magit walks a related-section chain instead
    /// (#137).
    pub fn rebuild(&mut self, ctx: &Context) {
        let anchors = self.selected.map_or_else(Vec::new, |i| {
            let mut anchors: Vec<_> = self.anchor_of(i).into_iter().collect();
            anchors.extend(self.related_anchors(ctx, i));
            anchors
        });
        self.nodes = ctx.build(&self.fold);
        // See `mark`: point is restored by identity, the mark is dropped.
        self.mark = None;
        if let Some(index) = anchors.iter().find_map(|a| self.find_anchor(a)) {
            self.selected = Some(index);
            return;
        }
        let clamped = self
            .selected
            .map(|i| i.min(self.nodes.len().saturating_sub(1)));
        self.selected = clamped.or(if self.nodes.is_empty() { None } else { Some(0) });
    }

    /// Folds one process-log entry's output away, by its position in the
    /// log - which is what the row's own position gives, since the buffer
    /// lists them in order.
    pub fn toggle_process(&mut self, index: usize, ctx: &Context) {
        if !self.fold.collapsed_processes.remove(&index) {
            self.fold.collapsed_processes.insert(index);
        }
        self.rebuild(ctx);
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn select(&mut self, index: usize) {
        self.selected = Some(index);
    }

    pub fn focused_node(&self) -> Option<&Node> {
        self.selected.and_then(|i| self.nodes.get(i))
    }

    /// Normally derived from the list area's height on each render; exposed
    /// so tests can exercise `move_page` without driving a real terminal.
    pub fn set_list_height(&mut self, height: u16) {
        self.list_height = height;
    }
}
