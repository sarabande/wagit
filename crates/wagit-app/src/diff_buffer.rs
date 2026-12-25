//! The diff buffer, in both the shapes magit gives it.
//!
//! **There is one diff widget, with two entry points** - checked, not
//! assumed: `magit-revision-mode` *derives from* `magit-diff-mode` and its
//! keymap's parent *is* `magit-diff-mode-map`. A revision buffer is a diff
//! buffer with a header block and the commit message prepended, so that is
//! how it is built here: one [`DiffBuffer`] whose [`DiffSubject`] decides
//! whether those extra rows appear. Giving `d r`/`d w` a buffer type of
//! their own would fork the row builder, which is the mistake the old log
//! popup made before it became a buffer.
//!
//! Like the log and process buffers it is a view over the one `Outline`.
//! It differs in one field: `return_to`. The log and process buffers
//! always bury back to status, while a diff can be opened from either, and
//! magit's `q` returns you where you came from rather than somewhere
//! fixed.

use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::{CommitDetail, FileEntry, StashDiff};
use wagit_view::node::{Node, RevisionSection, SectionKind};

use crate::app::Buffer;
use crate::outline::{Context, Outline};

/// What a diff buffer is showing.
// `Revision` is much larger than the other variants, and deliberately not
// boxed. The lint guards against wasting memory across many instances;
// there is at most *one* `DiffSubject` alive at a time - `App::diff` is a
// single `Option`, replaced when a diff opens and dropped when it is
// buried. Boxing would add an indirection at every construction and match
// site to save a few hundred bytes that only ever exist once.
#[allow(clippy::large_enum_variant)]
pub enum DiffSubject {
    /// A commit in full - magit's revision buffer.
    Revision(CommitDetail),
    /// A plain diff: the worktree, the index, or an arbitrary range.
    ///
    /// `title` is the buffer heading, and it is **magit's own sentence**
    /// rather than a slot wagit invented a filler for: this doc claimed
    /// "magit's diff buffer has no heading at all" until a dump showed
    /// `magit-diff-refresh-buffer` (magit-diff.el:2362) setting a
    /// header line for every one of them - `Changes in <range>`,
    /// `Changes from <rev> to working tree`, `Staged changes`. See
    /// `resolve`, which builds each. (#119)
    Plain {
        title: String,
        files: Vec<FileEntry>,
    },
    /// `m p`, `magit-merge-preview`: what merging a revision into the
    /// current branch would produce.
    ///
    /// A subject rather than a `Plain` file list because its rows are not
    /// `FileEntry`s - merge-tree's statuses are its own - and because the
    /// buffer is deliberately *less* capable than an ordinary diff: magit
    /// derives `magit-merge-preview-mode` from `magit-diff-mode` and then
    /// has `D` and the `-U` cycling refuse in it.
    MergePreview {
        /// `Preview merge of <rev> into <branch>`, magit's own header
        /// line, kept built so the view can borrow it like the log
        /// buffer's subject.
        heading: String,
        files: Vec<wagit_domain::types::MergePreviewFile>,
    },
    /// A stash in full - magit's `magit-stash-show`, which is its own mode
    /// rather than a diff buffer, because a stash is three diffs and not
    /// one. See [`wagit_domain::types::StashDiff`] for why they cannot be
    /// flattened into a single file list. `title` is the stash's own ref,
    /// as `git stash list` writes it - wagit heads every buffer, where
    /// magit's stash buffer has no heading line.
    Stash { title: String, diff: StashDiff },
}

impl DiffSubject {
    /// Every file this buffer's rows are built from, whichever shape it is.
    ///
    /// Borrowed rather than cloned, and a `Vec` rather than a slice,
    /// because a stash's files live in three separate lists that no single
    /// slice can span.
    pub fn files(&self) -> Vec<&FileEntry> {
        match self {
            DiffSubject::Revision(detail) => detail.diff.iter().collect(),
            DiffSubject::Plain { files, .. } => files.iter().collect(),
            // Its files are `MergePreviewFile`s, which this cannot hand
            // back - `build_diff_nodes` handles the buffer on its own.
            DiffSubject::MergePreview { .. } => Vec::new(),
            DiffSubject::Stash { diff, .. } => diff
                .unstaged
                .iter()
                .chain(&diff.staged)
                .chain(&diff.untracked)
                .collect(),
        }
    }

    /// The same files as fold keys, which `files()` cannot answer: a
    /// stash's three lists are three *sections*, and one path can appear
    /// in more than one of them carrying different hunks. Flattening them
    /// here would reintroduce the collision the key exists to prevent.
    pub fn foldable_files(&self) -> Vec<crate::outline::FileFold> {
        match self {
            DiffSubject::Revision(detail) => {
                detail.diff.iter().map(|e| (None, e.path.clone())).collect()
            }
            DiffSubject::Plain { files, .. } => {
                files.iter().map(|e| (None, e.path.clone())).collect()
            }
            DiffSubject::MergePreview { files, .. } => {
                files.iter().map(|f| (None, f.path.clone())).collect()
            }
            DiffSubject::Stash { diff, .. } => [
                (SectionKind::Unstaged, &diff.unstaged),
                (SectionKind::Staged, &diff.staged),
                (SectionKind::Untracked, &diff.untracked),
            ]
            .into_iter()
            .flat_map(|(kind, entries)| entries.iter().map(move |e| (Some(kind), e.path.clone())))
            .collect(),
        }
    }
}

/// What produced a diff buffer's rows.
///
/// [`DiffSubject`] holds the *answer* - the `FileEntry`s a read returned.
/// This is the question, kept so the read can be run again: `D`'s
/// `[Refresh] g` re-runs it, and `-U` re-runs it with a different context.
/// Without it a diff buffer could only ever show what it was built with,
/// which is why both rows were dim until this existed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffQuery {
    /// `d u`/`d s`: served from the snapshot the status buffer is already
    /// showing, deliberately without a second read - see
    /// `ContextProvider`'s note on why these differ from `RET`.
    SnapshotUnstaged,
    SnapshotStaged,
    /// `RET` on the `Unstaged changes`/`Staged changes` headers, which
    /// magit answers with a live `git diff` rather than from the buffer.
    Unstaged,
    Staged,
    /// `d w`: a revision against the worktree, which is neither section.
    ///
    /// **`rev` is the base and `None` means `HEAD`**, which is magit's own
    /// shape rather than a convenience for a second caller:
    /// `magit-diff-working-tree` is `(magit-diff-setup-buffer (or rev
    /// "HEAD") ...)` (magit-diff.el:1456). `d r` typed a **bare
    /// revision** is that same call reached through `magit-diff-range`, so
    /// it builds this rather than a [`DiffQuery::Range`] - a bare
    /// revision names one side, and git diffs the other against the
    /// worktree.
    ///
    /// A `Some` here is therefore *not* a range, and `D`'s `[Do]` rows
    /// refuse on it exactly as magit does: `magit-diff-switch-range-type`
    /// tests `magit-range-re` against the buffer's range and a bare
    /// revision does not match, so it raises "No range to change".
    Worktree {
        rev: Option<String>,
    },
    /// `d r`: any two revisions. `spec` is what was typed, kept because it
    /// is also the buffer's heading.
    Range {
        spec: String,
        from: String,
        to: String,
    },
    /// `RET` on a commit, or `d c`: the revision buffer.
    Revision(String),
    /// `RET` on a stash row, `z v`, or `d t`: three diffs, not one.
    ///
    /// All three rows are `magit-stash-show` (#108). `d t` used to build a
    /// `CommitFiles` variant of its own - a flat `commit_diff` against the
    /// stash's first parent, which silently dropped a `-u` stash's
    /// untracked files, since those live in `^3` and not in the stash
    /// commit's tree. One magit command, one query.
    Stash(u32),
    /// `m p`: the merge preview, which `g` re-runs as magit's refresh
    /// does - against the *merge base* each time, not against the
    /// `<rev>^..<rev>` range its setup records and never reads.
    MergePreview {
        rev: String,
    },
    /// `d p`: two files on disk, `git diff --no-index`. The only query
    /// here that names no revision and needs no repository - magit records
    /// it as `magit-buffer-diff-typearg` with a nil range, and its
    /// `magit-diff-type` is `'undefined` for exactly that reason.
    NoIndex {
        a: String,
        b: String,
    },
}

pub struct DiffBuffer {
    pub subject: DiffSubject,
    /// The read that produced `subject`, so it can be run again.
    pub query: DiffQuery,
    /// The arguments it was read with - magit's buffer-local
    /// `magit-buffer-diff-args`, kept apart from the status sections' own
    /// set exactly as magit keeps them apart.
    pub args: wagit_domain::types::DiffArgs,
    /// Magit's `magit-buffer-diff-files-suspended`, the other half of
    /// `D`'s `F`: the toggle *rotates* the active pathspec with this one,
    /// so turning the filter off remembers it and turning it back on
    /// restores it rather than re-prompting.
    pub(crate) paths_suspended: Vec<String>,
    pub outline: Outline,
    /// `pub(crate)` like `Buffer` itself: which buffer is showing is the
    /// session's business, asked through `view().header` from outside.
    pub(crate) return_to: Buffer,
}

impl DiffQuery {
    /// Which mode the buffer this read produces will be, and so which
    /// arm of `magit-diff--get-value` its arguments come from.
    pub fn mode(&self) -> DiffMode {
        match self {
            DiffQuery::Revision(_) => DiffMode::Revision,
            DiffQuery::Stash(_) => DiffMode::Stash,
            DiffQuery::MergePreview { .. } => DiffMode::MergePreview,
            // Everything else is `magit-diff-mode`: `magit-diff-unstaged`,
            // `-staged`, `-working-tree`, `-range` and `-dwim` all take a
            // bare `(magit-diff-arguments)`.
            //
            // **The `Stash` arm above is unobservable, and that is
            // magit's own redundancy rather than an oversight.**
            // `mode()` is read by `open_diff_buffer` (the `RET`/`z v`
            // route) and by `command_args`' log-files clause, which only
            // asks about `Revision`. Every popup row - `d t` included -
            // goes through `open_diff_buffer_with` carrying the
            // transient's own arguments. So mutating `Stash =>
            // DiffMode::Stash` to `Diff` leaves the workspace green: the
            // `--stat` that arm would drop is dropped again by
            // `command_args`, the same belt-and-braces pairing recorded
            // for `DiffMode::defaults`. Recorded rather than tested
            // around.
            _ => DiffMode::Diff,
        }
    }
}

impl DiffSubject {
    /// The same question of a buffer that is already open - what `D`'s
    /// `s` row writes, and what clause 1 compares against.
    pub fn mode(&self) -> DiffMode {
        match self {
            DiffSubject::Plain { .. } => DiffMode::Diff,
            DiffSubject::Revision(_) => DiffMode::Revision,
            DiffSubject::Stash { .. } => DiffMode::Stash,
            DiffSubject::MergePreview { .. } => DiffMode::MergePreview,
        }
    }
}

impl DiffBuffer {
    pub(crate) fn open(
        subject: DiffSubject,
        query: DiffQuery,
        args: wagit_domain::types::DiffArgs,
        return_to: Buffer,
    ) -> Self {
        let mut buffer = DiffBuffer {
            subject,
            query,
            args,
            paths_suspended: Vec::new(),
            outline: Outline::empty(),
            return_to,
        };
        buffer.rebuild();
        buffer.start_at_changed_files();
        buffer
    }

    /// A revision buffer opens with point on its first diffstat entry
    /// (the changed-files list) rather than the headers, so `RET` there
    /// goes straight to that file's diff. Other subjects keep the
    /// outline's default start.
    fn start_at_changed_files(&mut self) {
        if !matches!(self.subject, DiffSubject::Revision(_)) {
            return;
        }
        let first = self
            .outline
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::DiffStatFile { .. }));
        if let Some(index) = first {
            self.outline.select(index);
        }
    }

    pub fn rebuild(&mut self) {
        let DiffBuffer {
            subject,
            outline,
            args,
            ..
        } = self;
        outline.rebuild(&Context::Diff {
            subject,
            stat: args.stat,
        });
    }
}

/// Which of magit's diff-family major modes a buffer of this kind is.
///
/// It decides two things a plain `DiffQuery` cannot: the buffer's
/// `magit-diff-default-arguments` (clause 5 of `magit-diff--get-value`,
/// and the four modes genuinely differ), and which
/// `magit-diff-current-arguments` property `D`'s `s` row writes and a
/// visit reads back (clause 3). Magit keys both off `major-mode`; wagit
/// has one `Buffer::Diff` covering all four, so the mode rides on the
/// query and the subject instead.
///
/// **`eq`, not `derived-mode-p`** - `magit-revision-mode`,
/// `magit-stash-mode` and `magit-merge-preview-mode` all *derive* from
/// `magit-diff-mode`, and every place the cascade compares a mode uses
/// `eq`. So these four are disjoint, and a revision buffer answers
/// nothing that asks about `magit-diff-mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiffMode {
    /// `magit-diff-mode`, default arguments `("--stat" "--no-ext-diff")`.
    Diff,
    /// `magit-revision-mode`, `("--stat" "--no-ext-diff")`.
    Revision,
    /// `magit-stash-mode`, `("--no-ext-diff")` - **no diffstat**.
    Stash,
    /// `magit-merge-preview-mode`, `("--no-ext-diff")`.
    ///
    /// **An equivalent mutant, recorded rather than tested around**:
    /// mapping this to `Diff` on both `DiffQuery::mode` and
    /// `DiffSubject::mode` changes nothing any test can see, because the
    /// two things a mode decides are both unreachable here. `D` refuses
    /// outright in a merge-preview buffer (`magit-diff-refresh`'s own
    /// `user-error`), so neither the `s` row can write this mode's
    /// property nor the popup read its arguments back; and
    /// `build_diff_nodes` draws that buffer with its own node builder,
    /// which has no diffstat branch at all. It is named for what magit
    /// says rather than for an effect wagit can observe.
    ///
    /// The reason is in fact stronger than that, and different:
    /// `magit-merge-preview-setup-buffer` passes **no arguments at all**
    /// - it binds `magit-buffer-revision` and `magit-buffer-diff-range`
    ///   and nothing else - so `magit-buffer-diff-args` stays nil and
    ///   *nothing in magit ever consults this mode's property*. wagit runs
    ///   the full cascade for it, which is unobservable but is not what
    ///   magit says; magit says the property exists and no one reads it.
    MergePreview,
}

impl DiffMode {
    /// `(get mode 'magit-diff-default-arguments)` - clause 5.
    ///
    /// The whole difference between the four is `--stat`;
    /// `--no-ext-diff` is in all of them and means nothing here, wagit's
    /// diffs coming from gix rather than from a driver git could
    /// substitute.
    ///
    /// Only the `true` side is individually observable. `Stash`'s `false`
    /// is masked by `magit-stash-show`'s own `(delete "--stat" args)`,
    /// and `MergePreview`'s by that buffer's renderer, which draws no
    /// diffstat whatever the arguments say - both are magit's own
    /// redundancy, and `App::open_diff_buffer` records the consequence
    /// for mutation testing.
    pub fn defaults(self) -> wagit_domain::types::DiffArgs {
        wagit_domain::types::DiffArgs {
            stat: matches!(self, DiffMode::Diff | DiffMode::Revision),
            ..Default::default()
        }
    }
}

/// The rows of a diff buffer. A plain diff is its files and nothing else,
/// which is exactly what magit's diff buffer shows - no heading, no
/// preamble. A revision adds magit's order on top: the identity block,
/// the graph block, then the message.
///
/// The refs-and-hash line magit prints first is the buffer's *header*, not
/// a row - see `wagit_view::Header::Revision`.
pub fn build_diff_nodes(
    subject: &DiffSubject,
    stat: bool,
    fold: &crate::outline::FoldState,
) -> Vec<Node> {
    // A stash is three sections rather than a flat file list, so it does
    // not go through the shared heading/file path below at all.
    if let DiffSubject::Stash { diff, .. } = subject {
        return stash_nodes(diff, stat, fold);
    }
    // No diffstat and no heading. `magit-merge-preview-mode`'s own
    // `magit-diff-default-arguments` is `("--no-ext-diff")` alone -
    // which `DiffMode::MergePreview::defaults` says too, so `stat` is
    // already false by the time this runs and the hardcode is the same
    // belt-and-braces the stash's `--stat` delete is. Kept rather than
    // replaced by an `if stat` the argument can never make true.
    //
    // This read "where every other diff buffer's carries `--stat`" until
    // the four mode defaults were dumped side by side (#106):
    // `magit-stash-mode`'s omits it too.
    if let DiffSubject::MergePreview { files, .. } = subject {
        if files.is_empty() {
            return vec![Node::Empty];
        }
        return files
            .iter()
            .flat_map(|file| merge_preview_nodes(file, fold))
            .collect();
    }
    let files = subject.files();
    let mut nodes = match subject {
        DiffSubject::Plain { .. } => Vec::new(),
        DiffSubject::Revision(detail) => revision_heading(detail, fold),
        DiffSubject::Stash { .. } | DiffSubject::MergePreview { .. } => {
            unreachable!("returned above")
        }
    };
    if files.is_empty() {
        nodes.push(Node::Empty);
    } else {
        if stat {
            nodes.extend(diffstat_nodes(
                &files,
                fold.collapsed_sections.contains(&SectionKind::DiffStat),
            ));
        }
        nodes.extend(
            files
                .iter()
                .flat_map(|entry| crate::outline::build_file_nodes(entry, None, fold)),
        );
    }
    nodes
}

/// One merge-preview file: its heading, then its hunks - the same shape
/// `build_file_nodes` produces, with merge-tree's status carried onto the
/// row so the heading can read `changed f.txt (changed in both)`.
fn merge_preview_nodes(
    file: &wagit_domain::types::MergePreviewFile,
    fold: &crate::outline::FoldState,
) -> Vec<Node> {
    use wagit_domain::types::{ChangeKind, MergeStatus};
    let mut nodes = vec![Node::File {
        path: file.path.clone(),
        // What the row *is*, for everything keyed off a kind. The word it
        // draws comes from `merge_status` instead.
        kind: match file.status {
            MergeStatus::AddedInRemote | MergeStatus::AddedInBoth | MergeStatus::AddedInLocal => {
                ChangeKind::Added
            }
            MergeStatus::RemovedInBoth
            | MergeStatus::RemovedInLocal
            | MergeStatus::RemovedInRemote => ChangeKind::Deleted,
            MergeStatus::Merged | MergeStatus::ChangedInBoth => ChangeKind::Modified,
        },
        old_path: file.old_path.clone(),
        merge_status: Some(file.status),
        foldable: !file.hunks.is_empty(),
    }];
    if !fold.collapsed_files.contains(&(None, file.path.clone())) {
        for (hunk_index, hunk) in file.hunks.iter().enumerate() {
            nodes.push(Node::Hunk {
                path: file.path.clone(),
                hunk_index,
                ranges: hunk.ranges(),
                header: hunk.header(),
            });
            if !fold
                .collapsed_hunks
                .contains(&(None, file.path.clone(), hunk.ranges()))
            {
                nodes.extend(crate::outline::diff_line_nodes(
                    &file.path, hunk_index, hunk,
                ));
            }
        }
    }
    nodes
}

/// How many lines a file's hunks add and remove. Counted from the diff
/// already in hand rather than asking git for `--numstat`: the revision
/// buffer has every hunk loaded by the time it draws, so a second read
/// would only be a chance to disagree with what is on screen.
fn changed_lines(entry: &wagit_domain::types::FileEntry) -> (usize, usize) {
    entry.hunks.iter().fold((0, 0), |(added, removed), hunk| {
        hunk.lines
            .iter()
            .fold((added, removed), |(a, r), line| match line {
                wagit_domain::types::DiffLine::Add { .. } => (a + 1, r),
                wagit_domain::types::DiffLine::Del { .. } => (a, r + 1),
                _ => (a, r),
            })
    })
}

/// Magit's `(diffstat)` section: the summary as its heading, then one line
/// per file.
///
/// `--stat` is in the *default* diff arguments for both
/// `magit-revision-mode` and `magit-diff-mode`
/// (`(put 'magit-revision-mode 'magit-diff-default-arguments
/// '("--stat" "--no-ext-diff"))`), which is why every revision buffer opens
/// with one. Magit moves the summary line from the end of git's own output
/// to the top and makes it the section heading; that hoisting is what
/// `Node::DiffStat` records.
///
/// `collapsed` is decided by the caller rather than read from `fold`
/// here, because *which* fold entry answers depends on the buffer: a diff
/// or revision buffer has one diffstat and keys it globally through
/// `collapsed_sections`, while a stash buffer has three and keys each by
/// the section it sits in (#107).
fn diffstat_nodes(files: &[&wagit_domain::types::FileEntry], collapsed: bool) -> Vec<Node> {
    let stats: Vec<(String, usize, usize)> = files
        .iter()
        .map(|entry| {
            let (added, removed) = changed_lines(entry);
            (entry.path.clone(), added, removed)
        })
        .collect();
    let mut nodes = vec![Node::SectionHeader {
        title: diffstat_summary(&stats),
        kind: SectionKind::DiffStat,
    }];
    if !collapsed {
        nodes.extend(
            stats
                .iter()
                .map(|(path, added, removed)| Node::DiffStatFile {
                    path: path.clone(),
                    added: *added,
                    removed: *removed,
                }),
        );
    }
    nodes.push(Node::Spacer);
    nodes
}

/// git's own wording, plurals included: `22 files changed, 1467
/// insertions(+), 148 deletions(-)`. A zero half is omitted, as git omits
/// it.
///
/// `pub(crate)` rather than private: the log buffer's own per-commit
/// diffstat section (`outline::build::log_commit_diffstat_nodes`, #89)
/// reuses this for its heading text rather than a second copy of the
/// wording rules.
pub(crate) fn diffstat_summary(stats: &[(String, usize, usize)]) -> String {
    let files = stats.len();
    let added: usize = stats.iter().map(|(_, a, _)| a).sum();
    let removed: usize = stats.iter().map(|(_, _, r)| r).sum();
    fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
        if n == 1 { one } else { many }
    }
    let mut summary = format!("{files} {} changed", plural(files, "file", "files"));
    if added > 0 {
        summary.push_str(&format!(
            ", {added} {}(+)",
            plural(added, "insertion", "insertions")
        ));
    }
    if removed > 0 {
        summary.push_str(&format!(
            ", {removed} {}(-)",
            plural(removed, "deletion", "deletions")
        ));
    }
    summary
}

/// The rev a stash buffer's section heading is *valued* with - what `RET`
/// there opens as a revision (#107).
///
/// **It is the right-hand side of the range that section diffs, not a
/// name derived from the heading.** `magit-stash-show` builds the three
/// with `magit-stash-insert-section`, passing `rev` and `range`
/// separately:
///
/// ```text
/// Unstaged         range stash@{N}^2..stash@{N}    rev stash@{N}
/// Staged           range stash@{N}^..stash@{N}^2   rev stash@{N}^2
/// Untracked files  git show stash@{N}^3            rev stash@{N}^3
/// ```
///
/// So `Unstaged` names the stash commit itself while `Staged` names its
/// *index* parent - the two are one `^2` apart, and reading the heading
/// rather than the range gets them the wrong way round.
///
/// Returns `None` for any other kind: this is only ever asked of a stash
/// buffer, whose headings are these three and nothing else, and a
/// wildcard here would silently answer for a section added later.
pub(crate) fn stash_section_rev(index: u32, kind: SectionKind) -> Option<String> {
    let stash = format!("stash@{{{index}}}");
    match kind {
        SectionKind::Unstaged => Some(stash),
        SectionKind::Staged => Some(format!("{stash}^2")),
        SectionKind::Untracked => Some(format!("{stash}^3")),
        _ => None,
    }
}

/// The three sections magit's `magit-stash-show` renders, in its order.
///
/// Headings carry no counts - magit writes plain `Unstaged`, `Staged` and
/// `Untracked files` here, unlike the status buffer's `Unstaged changes
/// (1)`. An empty section is omitted entirely.
///
/// **`stat` draws a diffstat per section, not one for the buffer** (#107).
/// `magit-stash-insert-section` splices `magit-buffer-diff-args` into
/// each of its three `magit--insert-diff` calls, so `--stat` reaches all
/// three separately and each counts only its own files. Probed against a
/// real `magit-stash-show`: over the same stash the three read `2 files
/// changed, 3 insertions(+), 1 deletion(-)`, `1 file changed, 1
/// insertion(+)` and `1 file changed, 1 insertion(+)` - never the
/// flattened `4 files changed` a single buffer-wide stat would give.
///
/// The rows are composed here rather than by widening the status
/// buffer's `outline::build::file_section_nodes`: magit's status sections
/// carry no diffstat at all, so a `stat` parameter there would be
/// permanently false on one side, and the count-suffixed heading that
/// function writes is wrong for this buffer anyway. (The two shared a
/// `titled_file_section_nodes` helper until this took its own path; it
/// was folded back into its one remaining caller rather than left as a
/// pass-through documented for a caller it had lost.)
fn stash_nodes(diff: &StashDiff, stat: bool, fold: &crate::outline::FoldState) -> Vec<Node> {
    use crate::outline::build_file_nodes;
    use wagit_view::node::SectionKind;

    let mut nodes = Vec::new();
    for (title, kind, entries) in [
        ("Unstaged", SectionKind::Unstaged, &diff.unstaged),
        ("Staged", SectionKind::Staged, &diff.staged),
        ("Untracked files", SectionKind::Untracked, &diff.untracked),
    ] {
        if entries.is_empty() {
            continue;
        }
        nodes.push(Node::SectionHeader {
            title: title.to_string(),
            kind,
        });
        // The diffstat lives *inside* the section it describes, so
        // folding the section takes it away with the files - which is
        // what magit does, the block being children of the one `commit`
        // section.
        if !fold.collapsed_sections.contains(&kind) {
            if stat {
                let refs: Vec<&FileEntry> = entries.iter().collect();
                nodes.extend(diffstat_nodes(
                    &refs,
                    fold.collapsed_stash_diffstats.contains(&kind),
                ));
            }
            for entry in entries {
                nodes.extend(build_file_nodes(entry, Some(kind), fold));
            }
        }
        // Unconditional, expanded or not: `wagit-render`'s
        // `row::section_is_expanded` reads "header then Spacer" as
        // collapsed, so a conditional push would break that inference -
        // the same note `titled_file_section_nodes` carries.
        nodes.push(Node::Spacer);
    }
    if nodes.is_empty() {
        nodes.push(Node::Empty);
    }
    nodes
}

/// Everything a revision shows above its diff.
fn revision_heading(detail: &CommitDetail, fold: &crate::outline::FoldState) -> Vec<Node> {
    // Body text of the `(headers)` section, not sections of their own -
    // which is why `n` treats the four of them as one stop. Dumped (#148).
    let mut nodes = vec![
        field("Author:", signature(&detail.author)),
        field("AuthorDate:", detail.author.date.clone()),
        field("Commit:", signature(&detail.committer)),
        field("CommitDate:", detail.committer.date.clone()),
    ];

    // Folded, the block is its anchor and nothing else (#150): the first
    // identity line, standing in for the heading magit draws and wagit
    // puts in `View::header`. Everything below - message, signature,
    // diffstat, files - is a sibling section and is unaffected, which is
    // why this guards only this block rather than returning early.
    if fold.headers_collapsed {
        nodes.truncate(1);
        nodes.push(Node::Spacer);
        return finish_revision_heading(nodes, detail, fold);
    }

    // Magit separates the two blocks with a blank line, and omits any line
    // whose answer is empty rather than printing an empty one.
    // Every line below the blank opens a *child* section of `(headers)`,
    // under one of three types - so each is an `n` stop, where the four
    // above are one stop between them (#148). The type is magit's own, and
    // the value is its `magit-section-ident`: a parent by its sha, a tag
    // by its name, and the two ref lines by nothing at all.
    let mut graph = Vec::new();
    for parent in &detail.parents {
        graph.push(section_field(
            "Parent:",
            format!("{} {}", parent.sha, parent.summary),
            RevisionSection::Commit(parent.sha.clone()),
        ));
    }
    if !detail.merged.is_empty() {
        graph.push(section_field(
            "Merged:",
            detail.merged.join(" "),
            RevisionSection::RelatedRefs,
        ));
    }
    if !detail.contained.is_empty() {
        graph.push(section_field(
            "Contained:",
            detail.contained.join(" "),
            RevisionSection::RelatedRefs,
        ));
    }
    // Both tag lines: magit formats them `"%s (%s)"`
    // (magit-diff.el:3232/3241), and the `RevisionSection::Tag` beside each
    // takes the **bare tag, never the formatted value** - that is what
    // `RET` resolves as a revision (#151). The two read their counts from
    // different commands even though they share `TagDistance`; see
    // `wagit_git::revision`'s `follows`/`precedes`.
    if let Some(follows) = &detail.follows {
        graph.push(section_field(
            "Follows:",
            format!("{} ({})", follows.tag, follows.commits_since),
            RevisionSection::Tag(follows.tag.clone()),
        ));
    }
    if let Some(precedes) = &detail.precedes {
        graph.push(section_field(
            "Precedes:",
            format!("{} ({})", precedes.tag, precedes.commits_since),
            RevisionSection::Tag(precedes.tag.clone()),
        ));
    }
    if !graph.is_empty() {
        nodes.push(Node::Spacer);
        nodes.append(&mut graph);
    }

    nodes.push(Node::Spacer);
    finish_revision_heading(nodes, detail, fold)
}

/// The message and signature sections, which sit *below* the header block
/// as siblings of it - so they are unaffected by whether it is folded, and
/// both paths through [`revision_heading`] end here rather than emitting
/// them twice.
fn finish_revision_heading(
    mut nodes: Vec<Node>,
    detail: &CommitDetail,
    fold: &crate::outline::FoldState,
) -> Vec<Node> {
    nodes.extend(detail.message.lines().map(|line| Node::MessageLine {
        text: line.to_string(),
    }));
    nodes.push(Node::Spacer);
    if let Some(block) = &detail.signature {
        nodes.extend(signature_nodes(block, fold));
    }
    nodes
}

/// The `=g` signature block (#74): a heading (the hoisted `gpg: Good
/// signature from ...`/`gpg: Can't check signature ...` line) and,
/// unless folded shut, the raw `gpg:` lines as its body -
/// `magit-diff-wash-signature`'s own shape. Folded by default
/// (`FoldState::signature_expanded`), unlike every other section this
/// buffer draws - checked against a real Doom Magit revision buffer.
fn signature_nodes(
    block: &wagit_domain::types::SignatureBlock,
    fold: &crate::outline::FoldState,
) -> Vec<Node> {
    let mut nodes = vec![Node::SectionHeader {
        title: block.heading.clone(),
        kind: SectionKind::Signature { good: block.good },
    }];
    if fold.signature_expanded {
        nodes.extend(
            block
                .lines
                .iter()
                .map(|line| Node::Output { text: line.clone() }),
        );
    }
    nodes.push(Node::Spacer);
    nodes
}

fn field(label: &'static str, value: String) -> Node {
    Node::RevisionField {
        label,
        value,
        section: None,
    }
}

/// A header line that opens a section of its own, unlike [`field`] above.
fn section_field(label: &'static str, value: String, section: RevisionSection) -> Node {
    Node::RevisionField {
        label,
        value,
        section: Some(section),
    }
}

fn signature(signature: &wagit_domain::types::Signature) -> String {
    format!("{} <{}>", signature.name, signature.email)
}

/// The read a `DiffQuery` names, from the service and the snapshot alone.
///
/// Free rather than a method on `App`: it reads two of `App`'s fields and
/// none of its behaviour, and being free is what lets [`DiffBuffer`]
/// re-read itself like every other buffer.
pub(crate) fn resolve(
    service: &dyn GitService,
    snapshot: &wagit_domain::types::RepoSnapshot,
    query: &DiffQuery,
    args: &wagit_domain::types::DiffArgs,
) -> Result<DiffSubject, GitError> {
    // magit appends the `--` limit to *every* heading rather than to one
    // arm - the `pcase` sits outside its `cond` (magit-diff.el:2383) -
    // so it belongs here, where all of them are built.
    //
    // The plural is the **names joined**, not a count: `in files a, b`.
    let limit = match args.paths.as_slice() {
        [] => String::new(),
        [one] => format!(" in file {one}"),
        many => format!(" in files {}", many.join(", ")),
    };
    let plain = |title: &str, files| DiffSubject::Plain {
        title: format!("{title}{limit}"),
        files,
    };
    Ok(match query {
        DiffQuery::SnapshotUnstaged => plain("Unstaged changes", snapshot.unstaged.clone()),
        DiffQuery::SnapshotStaged => plain("Staged changes", snapshot.staged.clone()),
        DiffQuery::Unstaged => plain("Unstaged changes", service.diff_unstaged(args)?),
        DiffQuery::Staged => plain("Staged changes", service.diff_staged(args)?),
        // The headings below are magit's own, from
        // `magit-diff-refresh-buffer` (magit-diff.el:2362): `"Changes in
        // %s"` for a range matching `\.\.\|\^-`, and otherwise `"Changes
        // from %s to %s"` whose second `%s` is the literal `working
        // tree`. `d w`'s range is the literal `HEAD` there, so it reads
        // `Changes from HEAD to working tree` rather than a word of
        // wagit's own (#119).
        //
        // Two arms of that `cond` have no wagit counterpart and are
        // deliberately absent rather than ported blind: the `--cached`
        // one ends in `index` instead of `working tree`, but wagit's
        // staged read is its own query and already reads `Staged
        // changes`; and the `-R` swap needs a reverse switch this popup
        // does not offer. `Uncommitting changes` needs
        // `this-commit-command`, a repository-local magit sets after a
        // commit and wagit does not model at all.
        DiffQuery::Worktree { rev } => plain(
            &format!(
                "Changes from {} to working tree",
                rev.as_deref().unwrap_or("HEAD")
            ),
            service.diff_worktree(rev.as_deref(), args)?,
        ),
        DiffQuery::Range { spec, from, to } => plain(
            &format!("Changes in {spec}"),
            service.diff_range(from, to, args)?,
        ),
        DiffQuery::Revision(rev) => DiffSubject::Revision(service.commit_detail(rev, args)?),
        // `args` deliberately unused: magit passes nil for this
        // buffer's own, so the popup's switches - `--stat` included -
        // do not reach it. See `DiffOps::diff_no_index`.
        // **Not through `plain`**, because magit puts this arm *outside*
        // the concat that appends the `--` limit (magit-diff.el:2363):
        // `(if (equal typearg "--no-index") (format "Differences ...") (concat (cond ...) (pcase ...)))`.
        // Routing it through would head `d /` with a limit belonging to
        // some other buffer - and this row passes no `args` for the same
        // reason, magit handing it nil.
        DiffQuery::NoIndex { a, b } => DiffSubject::Plain {
            title: format!("Differences between {a} and {b}"),
            files: service.diff_no_index(a, b)?,
        },
        DiffQuery::MergePreview { rev } => {
            // `(or branch (magit-rev-verify "HEAD"))` - the branch by
            // name, or the detached head's own commit.
            let branch = service.current_branch();
            let into = branch.clone().unwrap_or_else(|| "HEAD".to_string());
            DiffSubject::MergePreview {
                heading: format!("Preview merge of {rev} into {into}"),
                files: service.merge_preview(&into, rev)?,
            }
        }
        DiffQuery::Stash(index) => DiffSubject::Stash {
            // `magit-stash-refresh-buffer` (magit-stash.el:629):
            // `(concat (capitalize magit-buffer-revision) " "
            //          (magit-rev-format "%s" magit-buffer-revision))`.
            // The capital is magit's `capitalize` of the ref itself, not
            // a spelling wagit picked, and the subject after it is the
            // stash's own - a heading this buffer was said to lack.
            //
            // The subject comes from the listing rather than a second
            // read: `list_stashes` already has it, and asking git again
            // for a string that is on screen is the kind of duplicate
            // read the status header's own `Tag:` line avoids.
            title: {
                let subject = service
                    .list_stashes()?
                    .into_iter()
                    .find(|stash| stash.index == *index)
                    .map(|stash| stash.message);
                match subject {
                    Some(subject) => format!("Stash@{{{index}}} {subject}"),
                    None => format!("Stash@{{{index}}}"),
                }
            },
            diff: service.stash_diff(*index, args)?,
        },
    })
}
