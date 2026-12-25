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
    /// A revision buffer's `(signature)` section (`=g`, #74) - magit's
    /// `magit-diff-wash-signature`. Its heading is the `gpg: Good
    /// signature from ...`/`gpg: Can't check signature ...` line, hoisted
    /// and duplicated the same way `DiffStat`'s summary is; the section
    /// is folded shut by default (unlike every other section here), and
    /// its body is the raw `gpg:` lines as `Node::Output` rows.
    ///
    /// `good` carries `SignatureBlock::good` - whether the heading is
    /// magit's "Good signature from" line, which the renderer paints
    /// `magit-signature-good` - so the render layer never has to re-run
    /// the text match `wagit_git::signature::parse` already did.
    Signature {
        good: bool,
    },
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

/// Which section a revision buffer's header line opens, for the lines that
/// open one at all.
///
/// `magit-insert-revision-headers` writes `Author:`, `AuthorDate:`,
/// `Commit:` and `CommitDate:` as plain body text of the enclosing
/// `(headers)` section, and opens a *child section* for each of the lines
/// below the blank - under three different types. Walked and dumped from
/// Magit 4.6.0 (#148); the ticket that filed this expected one type and
/// there are three.
///
/// The payload is magit's own `magit-section-ident` value for the line,
/// which is what [`crate::node::Node::RevisionField`]'s cursor identity is
/// built from - so two rows are the same row across a rebuild exactly when
/// magit says they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevisionSection {
    /// `Parent:`, one per parent. Ident `(commit . <sha>)`, so a merge's
    /// two parents are told apart by the sha they name. wagit carries the
    /// abbreviated sha where magit carries the full one; the value's only
    /// job is to distinguish rows within one buffer, which it does either
    /// way.
    Commit(String),
    /// `Merged:` and `Contained:`. Ident `(related-refs)` - carrying **no
    /// value at all**, so magit itself cannot tell the two lines apart,
    /// and neither does this. Reproduced rather than improved on: the
    /// consequence is that point on `Contained:` is restored to `Merged:`
    /// when the buffer rebuilds and both lines are present, which is what
    /// magit does. Dumped, not inferred - both lines came back with the
    /// identical `((related-refs) (headers) (commitbuf))`.
    RelatedRefs,
    /// `Follows:` and `Precedes:`. Ident `(tag . <name>)`. One commit
    /// cannot follow and precede the same tag, so the name separates these
    /// two lines without the label having to.
    Tag(String),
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
        /// Whether this file has hunks to fold at all - *not* whether they
        /// are currently shown, which the renderer reads by looking at the
        /// row after this one.
        ///
        /// The two questions are separable for a section heading, whose
        /// lookahead is sound because an empty section is omitted outright,
        /// so "no child row follows" can only mean folded. A file breaks
        /// that: an untracked file has no hunks ever, and a collapsed file
        /// has none right now, and the two are indistinguishable from the
        /// rows alone. Magit gates its own fold indicator on
        /// `magit-section-content-p`, and a live dump reports `children=0
        /// content=nil` for an untracked file section against `children=2
        /// content=t` for a modified one - so this field is that gate.
        foldable: bool,
        /// Set only in the merge-preview buffer (`m p`), whose file
        /// headings are merge-tree's rather than a working tree's: the
        /// word before the path is `changed`/`removed`/`merged` where an
        /// ordinary diff says `modified`/`deleted`, and the status is
        /// repeated after it in parentheses. `kind` is still filled in, so
        /// everything keyed off it (folding, hunk rows) is unchanged.
        merge_status: Option<wagit_domain::types::MergeStatus>,
    },
    Hunk {
        path: String,
        /// Which hunk of `path` this is *in the read that built these
        /// rows*, and what a stage/unstage/discard on it indexes into.
        /// Correct by construction within one build, and only within one:
        /// staging an earlier hunk renumbers everything after it, which is
        /// why it cannot also serve as an identity across a rebuild.
        hunk_index: usize,
        /// This hunk's four line numbers, which *are* stable across a
        /// rebuild and are magit's own identity for a hunk section -
        /// `(hunk nil (1 4) (1 4))` under `(file . "a.txt")`, dumped from
        /// Magit 4.6.0. Carried here so a fold key can name a hunk (#138)
        /// without re-parsing `header`, which the diff read already parsed
        /// these out of and which also carries git's function-context
        /// suffix.
        ranges: wagit_domain::types::HunkRanges,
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
        /// git's `%G?` verdict when the log was read with `=S`, which
        /// decides the hash's colour and nothing else - `magit-log-wash-rev`
        /// uses it for exactly that.
        signature: Option<wagit_domain::types::SignatureStatus>,
        summary: String,
        decoration: Option<String>,
        /// Author name and author date (epoch seconds) for the margin magit
        /// prints at the right edge of a commit row. Structural, like every
        /// other field here - turning a date into "3d" is the renderer's
        /// job, and needs an instant this layer has no business reading.
        author: String,
        date: i64,
        /// What the margin draws *instead* of author and age once `L x` is
        /// on - see [`wagit_domain::types::Commit::shortstat`], whose two
        /// levels of `Option` this carries unchanged: the outer is "the
        /// read was not asked for one", the inner "git reported none".
        shortstat: Option<Option<wagit_domain::types::ShortStat>>,
        /// The lanes git drew to this commit's left, verbatim - `"* "`, or
        /// `"| * "` on a side branch. Empty in the status buffer, which
        /// magit builds without `--graph`.
        graph: wagit_domain::types::GraphArt,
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
        graph: wagit_domain::types::GraphArt,
    },
    /// One line of the block `-h`/`++header` draws under a commit: a body
    /// line, a note line, `Author:`/`Committer:`, or one of the blanks
    /// between them.
    ///
    /// Not a section either, and for the same reason as [`Node::GraphLine`]
    /// above - checked rather than assumed. A real magit log buffer with
    /// `++header` on reports `children: 0` and no content for a commit,
    /// and `magit-section-toggle` there does nothing, so the block lives
    /// in the commit's *heading* region and `n`/`p` steps over it.
    HeaderLine {
        graph: wagit_domain::types::GraphArt,
        text: String,
    },
    /// `(longer)`: the "Type + to show more history" row `magit--insert-
    /// log` appends when the read came back exactly at its limit - the
    /// log, log-select and reflog buffers all reach this one function
    /// (#164). **Unlike `GraphLine`/`HeaderLine` above, this *is* a real
    /// stop**: probed against a live Doom Magit, `magit-section-forward`
    /// lands on it - `(magit-insert-section (longer) ...)` gives it a
    /// section of its own, just one with no heading and no content
    /// (`children: 0`, `TAB` inert, the same leaf shape a commit or a
    /// diffstat file line already has).
    LogLimitReached,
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
    /// One `stash@{N}` row, in the status buffer's Stashes section or in
    /// the stashes buffer `z l` opens. One variant for both, as magit
    /// gives both the `stash` section type and washes both with the same
    /// `stash` style.
    Stash {
        index: u32,
        message: String,
        /// The margin's two fields, carried the way `Node::Reflog` carries
        /// them - and, like that row's author, drawn in only one of the
        /// two buffers this row appears in: `magit-status-margin`'s INIT
        /// is nil, `magit-stashes-margin`'s is t.
        author: String,
        date: i64,
    },
    /// One header line of the revision buffer (`RET` on a commit):
    /// `Author:`, `Parent:`, `Merged:` and the rest. `label` is one of
    /// magit's fixed set and keeps its colon, so it is a literal rather
    /// than a key to look anything up by.
    RevisionField {
        label: &'static str,
        value: String,
        /// The section this line opens, or `None` when it is body text of
        /// the enclosing `(headers)` section - which `Author:`,
        /// `AuthorDate:`, `Commit:` and `CommitDate:` are.
        ///
        /// This is what makes the line an `n` stop, so it is not merely
        /// descriptive: a `Some` row is a section magit stops on, a `None`
        /// row is prose it walks over. The first `None` row stands in for
        /// `(headers)` itself, whose own heading is the refs-and-hash line
        /// that wagit draws as [`crate::View::header`] rather than as a row
        /// - so the top of the block is the only place point can rest to
        ///   mean "the headers section".
        section: Option<RevisionSection>,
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
        /// The tip's *committer* name and date - `magit-refs--maybe-
        /// format-margin`'s own `%cN%x00%ct`, committer rather than
        /// author (#167). `None` when the margin was not read, which is
        /// every read while the margin is invisible: the buffer pays for
        /// a commit lookup per ref only once `L L` turns it on.
        margin: Option<(String, i64)>,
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
    /// One row of a reflog buffer (`l r`/`l O`/`l H`), which magit makes a
    /// `commit` section like any other - so `n` stops on it and `RET`
    /// opens the commit.
    ///
    /// Its own variant rather than a `Commit`, following `Cherry`: the two
    /// columns before the message are this row's alone, and a `Commit`
    /// would have to carry them empty everywhere else.
    Reflog {
        sha: String,
        /// The row's number, counted from zero. Magit prints this and
        /// **not** the `HEAD@{N}` selector - the selector is read for its
        /// `--date=raw` payload and then dropped (`magit-log-wash-rev`
        /// inserts `(format "%-2s " (1- magit-log-count))`), which a dump
        /// of a real reflog buffer confirms.
        index: usize,
        /// The action column, padded to 16 by the renderer as magit pads
        /// it - see `wagit_domain::reflog`.
        action: String,
        summary: String,
        /// The margin's two fields, as every other commit-ish row carries
        /// them.
        author: String,
        date: i64,
    },
    /// Magit's "(empty)" - a revision whose diff has no content. That is
    /// every merge commit, since `git show` gives a merge no diff at all.
    Empty,
    /// One row of the modules-list buffer (`o l`, `magit-list-submodules`) -
    /// a flat `tabulated-list-mode` row, so no fold state and no section
    /// heading, matching the reflog/stashes buffers' own shape. Full
    /// column parity - see `wagit_domain::types::SubmoduleListEntry` for
    /// what each field means and why the four `unpulled`/`unpushed`
    /// fields are `None` (blank) rather than `Some(0)` when a module has
    /// no upstream/push-branch configured, where `stash_count`/
    /// `branch_count` are never blank.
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
