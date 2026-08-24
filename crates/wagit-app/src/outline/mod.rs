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

pub(crate) use build::titled_file_section_nodes;
pub use build::{FoldState, build_file_nodes, build_log_nodes, build_nodes, build_process_nodes};

use wagit_domain::types::{LogEntry, RepoSnapshot};

use wagit_view::node::Node;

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
    /// A diff, in either shape magit gives it: a plain one (worktree,
    /// index, a range) or a commit in full. One variant, because magit has
    /// one widget - `magit-revision-mode` derives from `magit-diff-mode`.
    Diff {
        subject: &'a crate::diff_buffer::DiffSubject,
    },
    Log {
        entries: &'a [LogEntry],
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
}

impl Context<'_> {
    fn build(&self, fold: &FoldState) -> Vec<Node> {
        match self {
            Context::Status { snapshot } => build_nodes(snapshot, fold),
            Context::Log { entries } => build_log_nodes(entries, fold),
            Context::Process { entries } => build_process_nodes(entries, fold),
            Context::Diff { subject } => crate::diff_buffer::build_diff_nodes(subject, fold),
            Context::Refs {
                listing,
                focus,
                counts,
                cherries,
            } => crate::refs_buffer::build_refs_nodes(listing, focus, *counts, cherries, fold),
            Context::Cherry { listing } => crate::cherry_buffer::build_cherry_nodes(listing, fold),
        }
    }

    /// Every working-tree file whose hunks `toggle_all` can fold. Empty in
    /// the log buffer, which has none.
    fn foldable_files(&self) -> Vec<String> {
        match self {
            Context::Status { snapshot, .. } => snapshot
                .unstaged
                .iter()
                .chain(&snapshot.staged)
                .map(|entry| entry.path.clone())
                .collect(),
            // A diff buffer's files fold like the working tree's, by path -
            // there is no `Node::Commit` row for them to hang off.
            Context::Diff { subject } => subject.files().iter().map(|e| e.path.clone()).collect(),
            Context::Log { .. }
            | Context::Process { .. }
            | Context::Refs { .. }
            | Context::Cherry { .. } => Vec::new(),
        }
    }
}

pub struct Outline {
    fold: FoldState,
    nodes: Vec<Node>,
    selected: Option<usize>,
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
            list_height: 0,
        }
    }

    /// Rebuilds the row list from scratch (immediate-mode: never patched in
    /// place) and clamps the cursor, which may now point past the end.
    pub fn rebuild(&mut self, ctx: &Context) {
        self.nodes = ctx.build(&self.fold);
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
