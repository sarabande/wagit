//! The outline's row model: a flat, ordered list of what the status buffer
//! shows. Structure only (`path`, `hunk_index`, `LineKind`) - no styling;
//! `wagit-render`'s `Row` adds that.

use wagit_domain::types::ChangeKind;
pub use wagit_domain::types::RefKind;

/// What goes in a refs row's leftmost column - magit's
/// `magit-refs--format-focus-column`, resolved by the builder because it
/// is the only layer that knows what the buffer is compared against and
/// how verbose it has been asked to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefFocus {
    /// This row *is* what the buffer is compared against. `@` when that is
    /// `HEAD` and `*` when it is a named ref - magit's own distinction,
    /// and the reason this carries a flag rather than being a bare
    /// boolean on the row.
    Marked { head: bool },
    /// Counted against the focus. Magit prints ahead as `<N`, behind as
    /// `N>` and level as `=`, checking ahead first - so a ref both ahead
    /// and behind reports only how far ahead it is.
    ///
    /// Note the arrows point the *opposite* way from the upstream marks
    /// beside the branch name. That is magit's convention, not a slip.
    Count { ahead: u32, behind: u32 },
    /// Nothing to show: counts are off, or this is a tag under
    /// `branch`-only verbosity.
    Blank,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SectionKind {
    /// The `Merging <heads> (N)` section, present only mid-merge.
    Merging,
    Untracked,
    Unstaged,
    Staged,
    Stashes,
    /// `Unpushed to <push-remote>` - magit's `unpushed "@{push}.."`.
    /// Inserted before the upstream section, as the default
    /// `magit-status-sections-hook` orders them.
    UnpushedToPushRemote,
    /// Magit's `unpushed "@{upstream}.."`, which is one section under two
    /// headings: `Unmerged into <upstream>` while the branch is ahead,
    /// `Recent commits` otherwise. Named for the latter because that is
    /// what it shows in a repository with no upstream at all.
    RecentCommits,
    /// `Unpulled from <push-remote>` - magit's `unpulled "..@{push}"`.
    UnpulledFromPushRemote,
    /// `Unpulled from <upstream>` - magit's `unpulled "..@{upstream}"`.
    UnpulledFromUpstream,
    /// The refs buffer's `Branches (N)` - magit's
    /// `magit-insert-local-branches`.
    LocalBranches,
    /// `Remote <name> (<url>) (N)`, one per configured remote.
    ///
    /// The only section kind that repeats in a buffer, which is why it
    /// carries which one it is: fold state is keyed by `SectionKind`, and
    /// without this, collapsing one remote would collapse them all. Magit
    /// keys its own visibility cache by `(type . value)` for the same
    /// reason - the value there being the remote's name. The index stands
    /// in for it because it keeps this enum `Copy` and hashable; a remote
    /// added or removed while a section is folded can shift the fold, which
    /// is the cost of that.
    RemoteBranches(usize),
    /// The refs buffer's `Tags (N)`.
    Tags,
    /// The cherry buffer's `Cherry commits (N)` - magit's
    /// `magit-insert-cherry-commits`.
    CherryCommits,
    /// The diffstat block a diff or revision buffer opens with - magit's
    /// `(diffstat)` section. Its heading is the `N files changed, ...`
    /// summary, which magit hoists there from the *end* of
    /// `git diff --stat`'s own output.
    DiffStat,
}

/// Whether a diff line is added, removed, or unchanged context - semantic
/// diff information (from `types::DiffLine`'s own discriminant), not
/// styling. `wagit-render`'s `build_rows` needs this to pick the +/-/space
/// marker and add/del background wash, and has only `Node`s to build from
/// (no access back to the original `Hunk`), so it has to live here rather
/// than be re-derived at the presentation layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Add,
    Del,
    /// git's `\ No newline at end of file`. Its own kind rather than
    /// `Context` because it is not one: it draws a `\` where a context
    /// line draws a space, and word-refinement pairs a removal with its
    /// replacement straight across it - as `diff--refine-hunk` does when
    /// it advances over `\` lines to find where the `+` run begins.
    /// (`refine_hunk` records where wagit and Emacs part company there;
    /// it is not the same algorithm.) Painted as context, which is where
    /// `magit-section-paint` falls through to for it.
    NoNewline,
    /// Conflict rendering, from an unmerged path's combined diff. Magit
    /// paints ours like a removal, theirs like an addition, and the base in
    /// its own colour, with the marker lines inverted as headings.
    OurHeading,
    Our,
    BaseHeading,
    Base,
    TheirHeading,
    Their,
}

#[derive(Debug)]
pub enum Node {
    /// `kind` is a machine-readable tag alongside the rendered `title` -
    /// added so fold/toggle logic (`wagit-app`) can identify which section
    /// this is without pattern-matching on title text, which would silently
    /// drift out of sync with whatever `build_nodes` actually renders.
    SectionHeader {
        title: String,
        kind: SectionKind,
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
    },
    /// Carries `path`/`hunk_index` (structural — needed to resolve which
    /// hunk a stage/unstage/discard on this line applies to), `kind`
    /// (semantic add/del/context) and the line's position on each side of
    /// the diff. `old_lineno` is `None` on an added line and `new_lineno`
    /// is `None` on a deleted one - a line only exists on one side there,
    /// and the gutter leaves that column blank rather than inventing a
    /// number. Styling is not carried: that's presentation, added by
    /// `wagit-render`'s own `Row`.
    DiffLine {
        path: String,
        hunk_index: usize,
        kind: LineKind,
        text: String,
        old_lineno: Option<u32>,
        new_lineno: Option<u32>,
    },
    Commit {
        sha: String,
        summary: String,
        decoration: Option<String>,
        /// Author name and author date (epoch seconds) for the margin magit
        /// prints at the right edge of a commit row. Structural, like every
        /// other field here - turning a date into "3d" is the renderer's
        /// job, and needs an instant this layer has no business reading.
        author: String,
        date: i64,
        /// The lanes git drew to this commit's left, verbatim - `"* "`, or
        /// `"| * "` on a side branch. Empty in the status buffer, which
        /// magit builds without `--graph`.
        graph: String,
    },
    /// A commit-less line of `--graph`'s output: the `|\` and `|/` where
    /// lanes fork and join.
    ///
    /// Not a section, deliberately. `magit-log-wash-rev` emits these
    /// *inside* the preceding commit's section and inserts no heading
    /// before them, so `n`/`p` steps commit to commit straight over them -
    /// which is why `navigate` lists this beside `RevisionField` and
    /// `MessageLine` rather than beside `Commit`.
    GraphLine {
        graph: String,
    },
    /// One `git` invocation in the `$` process buffer. `code` is its exit
    /// status; magit prints it right-aligned in three columns and reddens a
    /// non-zero one.
    Process {
        code: i32,
        command: String,
        expanded: bool,
    },
    /// A line of a process's output.
    Output {
        text: String,
    },
    Stash {
        index: u32,
        message: String,
    },
    /// One header line of the revision buffer (`RET` on a commit):
    /// `Author:`, `Parent:`, `Merged:` and the rest. `label` is one of
    /// magit's fixed set and keeps its colon, so it is a literal rather
    /// than a key to look anything up by.
    RevisionField {
        label: &'static str,
        value: String,
    },
    /// One line of a commit's full message, in the revision buffer. A log
    /// row shows only the summary; this is the rest of it.
    MessageLine {
        text: String,
    },
    /// One line of the diffstat: a path, how many lines changed, and the
    /// `+`/`-` histogram's two halves. The counts are carried rather than
    /// the drawn bar, because how many columns the bar gets depends on the
    /// terminal - that is the renderer's decision, not this layer's.
    DiffStatFile {
        path: String,
        added: usize,
        removed: usize,
    },
    /// One row of the refs buffer: a local branch, a remote branch or a
    /// tag. One variant for all three, as magit uses one row shape for all
    /// three - they differ only in which of these fields are filled.
    ///
    /// `pad` is the spaces between the primary column and what follows,
    /// and it is computed by the *builder* rather than here: magit sizes
    /// the primary column across the whole buffer (the widest local branch,
    /// clamped to 16..32) and then uses that one width for remotes and tags
    /// too. A renderer working row by row could not see that.
    Ref {
        kind: RefKind,
        /// Short name: the branch, the branch with its remote prefix
        /// stripped, or the tag. Empty for a detached HEAD, which magit
        /// renders `(detached)` - a presentation choice, so the renderer
        /// makes it.
        name: String,
        /// The full refname (`refs/heads/main`, `refs/remotes/origin/main`,
        /// `refs/tags/v1`), which is what folds and what the cherry read is
        /// keyed by. The displayed `name` cannot serve: a remote branch
        /// shows without its prefix, and a tag may share a branch's name.
        /// Empty for the detached-HEAD pseudo-row, which has no ref and so
        /// no body.
        ///
        /// No `expanded` flag sits beside it: magit draws no fold marker on
        /// a ref row (the focus column occupies that space), so whether the
        /// body is showing is visible only in whether the cherry rows are
        /// there.
        id: String,
        focus: RefFocus,
        /// The columns the focus column occupies before its trailing
        /// space - `magit-refs-focus-column-width` (5) when the buffer
        /// shows counts, 1 when it does not. Buffer-wide, like `pad`, so
        /// the builder resolves it: a tag under `branch` verbosity still
        /// reserves the wide column even though it has nothing to put in
        /// it.
        focus_width: usize,
        /// This branch against *its own* upstream, printed `1>` and `<1`.
        /// Both zero for a remote branch or a tag, neither of which has an
        /// upstream.
        ahead: u32,
        behind: u32,
        /// The upstream's short name, drawn between the padding and the
        /// summary.
        upstream: Option<String>,
        /// Git's `[gone]`: magit keeps the name and reddens it.
        upstream_gone: bool,
        /// The commit's subject, or an annotated tag's own message.
        summary: String,
        /// The commit this ref points at, an annotated tag peeled through -
        /// what `RET` opens. Magit's `magit-visit-ref` falls through to
        /// `magit-show-commit` unless `magit-visit-ref-behavior` has been
        /// customised, and it has not been here.
        sha: String,
        pad: usize,
    },
    /// One commit in a ref row's body - `git cherry -v`, as
    /// `magit-refs--insert-cherry-commits` inserts it. A `commit` section
    /// like any other, so `n` stops on it and `RET` opens it.
    ///
    /// `indent` is `(1- magit-refs-focus-column-width)` when the buffer
    /// shows commit counts and zero when it does not - magit indents these
    /// under the wide focus column and not under the narrow one. Buffer-wide,
    /// so the builder resolves it.
    Cherry {
        /// Git's `-`: an equivalent patch is already on the focus side,
        /// which is what a cherry-pick or a rebase leaves behind. Magit
        /// faces the two markers differently.
        equivalent: bool,
        sha: String,
        summary: String,
        indent: usize,
        /// The margin's two fields, as a commit row carries them.
        /// `magit-log-wash-rev` draws a margin on a cherry row too, and
        /// `magit-cherry-margin` has it on - unlike `magit-refs-margin`,
        /// so these go unused in the refs buffer and drawn in the cherry
        /// one.
        author: String,
        date: i64,
    },
    /// Magit's "(empty)" - a revision whose diff has no content. That is
    /// every merge commit, since `git show` gives a merge no diff at all.
    Empty,
    Spacer,
}
