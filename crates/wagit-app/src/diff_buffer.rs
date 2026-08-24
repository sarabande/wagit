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

use wagit_domain::types::{CommitDetail, FileEntry, StashDiff};
use wagit_view::node::{Node, SectionKind};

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
    /// `title` names it for the buffer heading - magit's diff buffer has
    /// no heading at all, but wagit heads every buffer, so this fills the
    /// slot the log's "Commits in main" fills.
    Plain {
        title: String,
        files: Vec<FileEntry>,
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
            DiffSubject::Stash { diff, .. } => diff
                .unstaged
                .iter()
                .chain(&diff.staged)
                .chain(&diff.untracked)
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
    /// `d w`: HEAD against the worktree, which is neither section.
    Worktree,
    /// `d r`: any two revisions. `spec` is what was typed, kept because it
    /// is also the buffer's heading.
    Range {
        spec: String,
        from: String,
        to: String,
    },
    /// `RET` on a commit, or `d c`: the revision buffer.
    Revision(String),
    /// A commit's files as a plain diff rather than a revision - `d t`,
    /// which magit points at a stash ref.
    CommitFiles {
        title: String,
        rev: String,
    },
    /// `RET` on a stash row: three diffs, not one.
    Stash(u32),
}

pub struct DiffBuffer {
    pub subject: DiffSubject,
    /// The read that produced `subject`, so it can be run again.
    pub query: DiffQuery,
    /// The arguments it was read with - magit's buffer-local
    /// `magit-buffer-diff-args`, kept apart from the status sections' own
    /// set exactly as magit keeps them apart.
    pub args: wagit_domain::types::DiffArgs,
    pub outline: Outline,
    /// `pub(crate)` like `Buffer` itself: which buffer is showing is the
    /// session's business, asked through `view().header` from outside.
    pub(crate) return_to: Buffer,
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
            outline: Outline::empty(),
            return_to,
        };
        buffer.rebuild();
        buffer
    }

    pub fn rebuild(&mut self) {
        let DiffBuffer {
            subject, outline, ..
        } = self;
        outline.rebuild(&Context::Diff { subject });
    }
}

/// The rows of a diff buffer. A plain diff is its files and nothing else,
/// which is exactly what magit's diff buffer shows - no heading, no
/// preamble. A revision adds magit's order on top: the identity block,
/// the graph block, then the message.
///
/// The refs-and-hash line magit prints first is the buffer's *header*, not
/// a row - see `wagit_view::Header::Revision`.
pub fn build_diff_nodes(subject: &DiffSubject, fold: &crate::outline::FoldState) -> Vec<Node> {
    // A stash is three sections rather than a flat file list, so it does
    // not go through the shared heading/file path below at all.
    if let DiffSubject::Stash { diff, .. } = subject {
        return stash_nodes(diff, fold);
    }
    let files = subject.files();
    let mut nodes = match subject {
        DiffSubject::Plain { .. } => Vec::new(),
        DiffSubject::Revision(detail) => revision_heading(detail),
        DiffSubject::Stash { .. } => unreachable!("returned above"),
    };
    if files.is_empty() {
        nodes.push(Node::Empty);
    } else {
        nodes.extend(diffstat_nodes(&files, fold));
        nodes.extend(
            files
                .iter()
                .flat_map(|entry| crate::outline::build_file_nodes(entry, fold)),
        );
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
fn diffstat_nodes(
    files: &[&wagit_domain::types::FileEntry],
    fold: &crate::outline::FoldState,
) -> Vec<Node> {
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
    if !fold.collapsed_sections.contains(&SectionKind::DiffStat) {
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
fn diffstat_summary(stats: &[(String, usize, usize)]) -> String {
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

/// The three sections magit's `magit-stash-show` renders, in its order.
///
/// Headings carry no counts - magit writes plain `Unstaged`, `Staged` and
/// `Untracked files` here, unlike the status buffer's `Unstaged changes
/// (1)`. An empty section is omitted entirely, which
/// `titled_file_section_nodes` already does.
fn stash_nodes(diff: &StashDiff, fold: &crate::outline::FoldState) -> Vec<Node> {
    use crate::outline::titled_file_section_nodes;
    use wagit_view::node::SectionKind;

    let mut nodes = Vec::new();
    for (title, kind, entries) in [
        ("Unstaged", SectionKind::Unstaged, &diff.unstaged),
        ("Staged", SectionKind::Staged, &diff.staged),
        ("Untracked files", SectionKind::Untracked, &diff.untracked),
    ] {
        nodes.extend(titled_file_section_nodes(
            title.to_string(),
            kind,
            entries,
            fold,
        ));
    }
    if nodes.is_empty() {
        nodes.push(Node::Empty);
    }
    nodes
}

/// Everything a revision shows above its diff.
fn revision_heading(detail: &CommitDetail) -> Vec<Node> {
    let mut nodes = vec![
        field("Author:", signature(&detail.author)),
        field("AuthorDate:", detail.author.date.clone()),
        field("Commit:", signature(&detail.committer)),
        field("CommitDate:", detail.committer.date.clone()),
    ];

    // Magit separates the two blocks with a blank line, and omits any line
    // whose answer is empty rather than printing an empty one.
    let mut graph = Vec::new();
    for parent in &detail.parents {
        graph.push(field(
            "Parent:",
            format!("{} {}", parent.sha, parent.summary),
        ));
    }
    if !detail.merged.is_empty() {
        graph.push(field("Merged:", detail.merged.join(" ")));
    }
    if !detail.contained.is_empty() {
        graph.push(field("Contained:", detail.contained.join(" ")));
    }
    if let Some(follows) = &detail.follows {
        graph.push(field(
            "Follows:",
            format!("{} ({})", follows.tag, follows.commits_since),
        ));
    }
    if let Some(precedes) = &detail.precedes {
        graph.push(field("Precedes:", precedes.clone()));
    }
    if !graph.is_empty() {
        nodes.push(Node::Spacer);
        nodes.append(&mut graph);
    }

    nodes.push(Node::Spacer);
    nodes.extend(detail.message.lines().map(|line| Node::MessageLine {
        text: line.to_string(),
    }));
    nodes.push(Node::Spacer);
    nodes
}

fn field(label: &'static str, value: String) -> Node {
    Node::RevisionField { label, value }
}

fn signature(signature: &wagit_domain::types::Signature) -> String {
    format!("{} <{}>", signature.name, signature.email)
}
