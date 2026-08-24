/// Mirrors `git status --porcelain`'s conflict codes (`DD`/`AU`/`UD`/`UA`/
/// `DU`/`AA`/`UU`) - one variant per way a merge/rebase/cherry-pick can
/// leave a path unresolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictReason {
    BothDeleted,
    AddedByUs,
    DeletedByThem,
    AddedByThem,
    DeletedByUs,
    BothAdded,
    BothModified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Untracked,
    Conflict(ConflictReason),
}

/// Which part of a conflict a combined-diff line belongs to.
///
/// Magit paints these with dedicated faces and, crucially, *tracks the
/// side*: after a `<<<<<<<` heading every line is "ours" until a
/// `|||||||`, then "base", then "theirs" after `=======`. That is what
/// makes a conflict readable rather than a wall of additions - the three
/// candidate versions are told apart by colour, not just by the markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPart {
    /// The `<<<<<<< HEAD` line.
    OurHeading,
    Our,
    /// The `||||||| <base>` line.
    BaseHeading,
    Base,
    /// The `=======` and `>>>>>>> <ref>` lines - magit gives both the same
    /// face.
    TheirHeading,
    Their,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    Context {
        text: String,
        old_lineno: u32,
        new_lineno: u32,
    },
    Add {
        text: String,
        new_lineno: u32,
    },
    Del {
        text: String,
        old_lineno: u32,
    },
    /// A line inside a conflict region of an unmerged path's combined
    /// diff. `marker` is git's own prefix columns (`++`, ` +`, `+ `), kept
    /// as text because a combined diff has one column per parent rather
    /// than a single sign.
    Conflict {
        text: String,
        marker: String,
        part: ConflictPart,
        new_lineno: u32,
    },
    /// git's `\ No newline at end of file`, following the line it speaks
    /// about - the old side's last line, the new side's, or the one
    /// context line that is both.
    ///
    /// A *line* rather than a flag on its neighbour, because that is what
    /// it is everywhere else: git emits it into the patch body, libgit2
    /// gives it its own line type, and magit washes it as hunk body
    /// (`magit-diff-wash-hunk`'s loop accepts `-`, `+`, space **and**
    /// `\`) painted like a context line. It carries no line number - it
    /// occupies no line on either side.
    ///
    /// Its absence used to corrupt data rather than merely lose a row: a
    /// patch that omits it claims the file ends in a newline, which makes
    /// `git apply` refuse the last hunk of a file that doesn't, and
    /// silently points a restored symlink at `"target\n"` - a blob's
    /// content *is* the link target, and never ends in a newline.
    NoNewline,
}

impl DiffLine {
    /// The marker's text after the sign column, in git's own spelling -
    /// the leading `\` is the sign, the same way `+`/`-`/space are, and so
    /// belongs to whoever renders or emits the line rather than to the
    /// text. Shared so the patch wagit writes and the row it draws cannot
    /// drift apart.
    pub const NO_NEWLINE_TEXT: &'static str = " No newline at end of file";
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub lines: Vec<DiffLine>,
}

impl Hunk {
    /// Git's own spelling, which magit renders verbatim: the count is
    /// **omitted when it is 1**, so a one-line change reads `@@ -5 +5 @@`
    /// rather than `@@ -5,1 +5,1 @@`. Checked against `git diff -U0`,
    /// which produces nothing but such headers.
    pub fn header(&self) -> String {
        fn side(start: u32, count: u32) -> String {
            if count == 1 {
                start.to_string()
            } else {
                format!("{start},{count}")
            }
        }
        format!(
            "@@ -{} +{} @@",
            side(self.old_start, self.old_count),
            side(self.new_start, self.new_count)
        )
    }
}

/// A file's git mode, to the resolution a patch has to care about.
///
/// Deliberately **not** `Default`: a patch that adds or deletes a file has
/// to name its mode, and a default would silently mean "regular file" for
/// anything that forgot to answer - which is the exact bug this type
/// exists to close. An executable that lost its `+x`, or a symlink that
/// became a regular file holding its target as text, both used to happen
/// silently because `patch_preamble` had nothing to read and hardcoded
/// `100644`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryMode {
    /// `100644`
    Regular,
    /// `100755`
    Executable,
    /// `120000` - content is the link target, not file data.
    Symlink,
    /// `160000`, a submodule's recorded commit. Carried for completeness
    /// rather than support: a gitlink has no text hunks, so it never
    /// reaches a patch. Naming it means a future one fails loudly instead
    /// of being quietly mislabelled a regular file.
    Gitlink,
}

/// What a status read produces: `(branch, untracked, unstaged, staged)`.
///
/// Named because the shape recurs across the port, its implementation and
/// every caller, and because a bare four-tuple of three identical `Vec`s
/// gives a reader no way to tell which is which.
///
/// A conflicted path appears in **both** `unstaged` and `staged`, as magit
/// shows it: the worktree still has markers in it and the index still holds
/// three stages, which are two different facts about one path.
pub type StatusRead = (Branch, Vec<FileEntry>, Vec<FileEntry>, Vec<FileEntry>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    /// The mode of whichever side actually has the file: the worktree for
    /// an addition, the index or tree for a deletion. Only `Added`/
    /// `Deleted` patches emit a mode line at all, but the field is carried
    /// on every entry rather than made optional - it belongs to the *read*
    /// that produced this entry, and a revision buffer's file may have a
    /// different mode today than in the commit being shown.
    pub mode: EntryMode,
    pub hunks: Vec<Hunk>,
}

/// One side of a commit's authorship - magit's revision buffer shows both
/// the author and the committer, even when they are the same person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub name: String,
    pub email: String,
    /// Already formatted in git's default style ("Tue Aug 18 11:13:36 2026
    /// -0600"), because that is a fact about the commit rather than a
    /// presentation choice: it is the timezone the commit was *made* in,
    /// which is lost the moment it becomes a timestamp.
    pub date: String,
}

/// The nearest tag before a commit, and how many commits separate them -
/// `git describe --tags` split into its parts. Magit renders it
/// "v1.0 (3)", and 0 means the tag is on the commit itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagDistance {
    pub tag: String,
    pub commits_since: u32,
}

/// Everything magit's revision buffer (`RET` on a commit) shows about one
/// commit: who wrote it and when, where it sits in the graph, its full
/// message, and its diff.
///
/// A superset of [`Commit`] rather than an extension of it - a log row and
/// a revision buffer answer different questions, and every field here
/// costs a read that a log listing must not pay per row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDetail {
    /// The full 40-character hash. Magit prints it in full here, unlike a
    /// log row's abbreviation.
    pub sha: String,
    /// Ref names pointing at this commit, unjoined - magit separates them
    /// with spaces in this buffer and with commas in a log row, so the
    /// joining belongs to whoever renders it.
    pub refs: Vec<String>,
    pub author: Signature,
    pub committer: Signature,
    /// One entry per parent, so a merge commit lists two. Carries each
    /// parent's abbreviated sha and summary, as magit's `Parent:` line does.
    pub parents: Vec<Commit>,
    /// Local branches already merged into this commit (`branch --merged`).
    /// Empty means magit omits the line entirely.
    pub merged: Vec<String>,
    /// Local branches that contain this commit (`branch --contains`).
    pub contained: Vec<String>,
    pub follows: Option<TagDistance>,
    /// The nearest tag that contains this commit (`describe --contains`).
    pub precedes: Option<String>,
    /// The complete message, summary and body - a log row shows only the
    /// summary.
    pub message: String,
    /// Empty for a merge commit, which magit renders as "(empty)".
    pub diff: Vec<FileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub summary: String,
    /// Ref names pointing at this commit, comma-joined (local branches,
    /// then remote-tracking branches, then tags) - matches Magit's log
    /// decoration shown inline next to a log entry, e.g. `ca64ba6 main
    /// second commit not pushed`. No `HEAD -> ` text prefix even for the
    /// checked-out branch - see `refs::decorations`'s doc comment for why.
    /// `None` when nothing
    /// points here.
    pub decoration: Option<String>,
    /// The author's name, for the margin magit prints at the right edge of
    /// a commit row (`magit-log-margin`'s AUTHOR field).
    pub author: String,
    /// The **author** date, seconds since the epoch - the margin shows this
    /// rather than the committer date unless
    /// `magit-log-margin-show-committer-date` is set, and it is nil by
    /// default. Seconds rather than a formatted string because the margin
    /// renders an *age* ("3d"), which is only computable from the instant.
    pub date: i64,
}

/// What a diff buffer is currently showing, as arguments rather than a
/// fixed read - `DiffArgs` is to the diff buffer what [`LogArgs`] is to the
/// log.
///
/// Magit keeps **two** such sets and does not share them: the status
/// buffer's sections are washed with `magit-diff-section-arguments` and a
/// diff or revision buffer with `magit-diff-arguments` (dumped as
/// `("--no-ext-diff")` and `nil`). So context lines toggled in one do not
/// follow into the other, which is why this is passed in rather than read
/// from anywhere global.
///
/// [`Default`] is git's own: three lines of context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffArgs {
    /// `-U`, magit's "Context lines".
    pub context: u32,
    /// `-w`/`-b`, magit's "Ignore all whitespace"/"Ignore whitespace
    /// changes".
    pub whitespace: Whitespace,
}

impl Default for DiffArgs {
    fn default() -> Self {
        DiffArgs {
            context: 3,
            whitespace: Whitespace::Significant,
        }
    }
}

/// How whitespace is weighed when deciding whether two lines differ -
/// `git diff`'s `--ignore-all-space` (`-w`) and `--ignore-space-change`
/// (`-b`), which magit binds in that order.
///
/// This changes only what counts as a *change*. The lines are still shown
/// as they were written, and git shows the **after** side of a line that
/// differs only in whitespace - checked against `git diff -w`, which
/// prints the new indentation on a context line.
///
/// `-w` wins when both are toggled: git's xdiff tests
/// `XDF_IGNORE_WHITESPACE` before `XDF_IGNORE_WHITESPACE_CHANGE`, and
/// ignoring all whitespace subsumes ignoring changes in its amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Whitespace {
    #[default]
    Significant,
    /// `-b`: whitespace at line end is ignored, and any run of whitespace
    /// is equivalent to any other run. A run and *no* run still differ -
    /// which is what separates this from `-w`.
    IgnoreChange,
    /// `-w`: whitespace is not compared at all.
    IgnoreAll,
}

/// Which `--*-order` the log walks in - magit's `-o`, a `transient-switches`
/// infix that cycles rather than toggling.
///
/// `None` on [`LogArgs`] means git's own default, which `--graph` makes
/// `--topo-order` anyway; naming it explicitly is a different argument from
/// leaving it out, so the absence is modelled rather than defaulted here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogOrder {
    Topo,
    AuthorDate,
    Date,
}

impl LogOrder {
    pub fn flag(self) -> &'static str {
        match self {
            LogOrder::Topo => "--topo-order",
            LogOrder::AuthorDate => "--author-date-order",
            LogOrder::Date => "--date-order",
        }
    }
}

/// What the log buffer is currently showing, as arguments rather than as a
/// fixed read.
///
/// Magit keeps this per buffer (`magit-buffer-log-args`), which is what
/// makes `l`'s switches and `L` (`magit-log-refresh`) two ways of editing
/// one thing: `l` opens a buffer with these, `L` changes the ones the
/// showing buffer already has and re-reads.
///
/// [`Default`] is magit's own `(get 'magit-log-mode
/// 'magit-log-default-arguments)` - `("--graph" "-n256" "--decorate")` -
/// so a log opened without touching a switch matches magit's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogArgs {
    /// `-n`. Magit's `-n256`, which the reference configuration leaves
    /// alone (the
    /// *status* buffer's own count is a different setting).
    pub limit: usize,
    /// `--graph`.
    pub graph: bool,
    /// `--decorate`. Not a pass-through: wagit reads ref labels from gix
    /// keyed by the full sha rather than parsing `%D`, so this decides
    /// whether that lookup happens at all.
    pub decorate: bool,
    /// `--reverse`.
    pub reverse: bool,
    /// `--simplify-by-decoration`.
    pub simplify_by_decoration: bool,
    pub order: Option<LogOrder>,
    /// `--author=`.
    pub author: Option<String>,
    /// `--grep=`.
    pub grep: Option<String>,
    /// `-G`: commits whose diff contains a match for this regex.
    pub search_changes: Option<String>,
    /// `-S`: commits that change the number of occurrences of this string.
    pub search_occurrences: Option<String>,
    /// `--follow`, which git accepts only alongside a single path.
    pub follow: bool,
    /// Paths after `--`.
    pub paths: Vec<String>,
}

impl Default for LogArgs {
    fn default() -> Self {
        LogArgs {
            limit: 256,
            graph: true,
            decorate: true,
            reverse: false,
            simplify_by_decoration: false,
            order: None,
            author: None,
            grep: None,
            search_changes: None,
            search_occurrences: None,
            follow: false,
            paths: Vec::new(),
        }
    }
}

/// One *line* of the log buffer, which is not the same thing as one commit.
///
/// `git log --graph` draws lanes to the left of each commit and emits
/// extra, commit-less lines where those lanes fork or join (`|\`, `|/`).
/// Magit keeps both: `magit-log-wash-rev` inserts the graph verbatim
/// beside the hash, then loops over the following graph-only lines
/// indenting each one, *inside* the enclosing commit section. So the log
/// is a sequence of lines of which some carry a commit - which is what
/// this enum says, rather than a `Commit` with a graph field that would be
/// empty everywhere except here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEntry {
    /// A commit row and the graph columns git drew to its left, kept
    /// verbatim. Git reserves `2n-1` columns for n lanes, so this is `"* "`
    /// beside one lane and `"*   "` beside a merge - deliberately ragged,
    /// because magit inserts git's string rather than padding to a common
    /// width.
    Commit { commit: Commit, graph: String },
    /// A graph-only line, carrying no commit. Renders, but is not a
    /// section: magit emits these inside the preceding commit's section
    /// without a heading of their own, so `n`/`p` steps over them.
    Graph(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    pub index: u32,
    pub message: String,
}

/// What magit's `magit-stash-show` renders: three diffs, one per parent of
/// the stash's merge commit, *not* one flattened diff.
///
/// `git stash` stores a merge whose parents are HEAD, the index state
/// (`^2`), and - only when stashed with `-u` - the untracked files (`^3`).
/// Magit shows those three separately, which matters because one path can
/// appear in two of them carrying different content: staged once, then
/// dirtied again in the worktree. Flattening loses that distinction rather
/// than merely reordering it.
///
/// A section with no entries is omitted at render time, as magit omits it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StashDiff {
    /// `git diff stash@{N}^2 stash@{N}` - index against worktree.
    pub unstaged: Vec<FileEntry>,
    /// `git diff stash@{N}^ stash@{N}^2` - HEAD against index.
    pub staged: Vec<FileEntry>,
    /// `git show stash@{N}^3`, empty when that parent does not exist.
    pub untracked: Vec<FileEntry>,
}

/// One entry of `git worktree list --porcelain`.
///
/// `is_main` marks the worktree that owns the shared `.git` directory.
/// Magit's `m`/`k` refuse it — moving or deleting it would take the
/// repository with it — and that is a *different* question from "the one
/// we are looking at now", which is what `g` excludes instead. Conflating
/// the two is the easy mistake here, so they are never derived from each
/// other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: String,
    /// The commit checked out there. `None` for a bare worktree.
    pub head: Option<String>,
    /// The branch checked out there, short name. `None` when detached.
    pub branch: Option<String>,
    pub bare: bool,
    pub is_main: bool,
    /// The worktree this session is looking at. Resolved in `wagit-git`,
    /// which is the only layer that knows a path at all - `App` has none,
    /// since its `GitService` is already scoped to one repository.
    ///
    /// Separate from `is_main` on purpose: `Z g` excludes *this* one
    /// (visiting where you already are is a no-op), while `Z m`/`Z k`
    /// exclude the *main* one (it owns the shared `.git`). They coincide
    /// only when you happen to be in the main worktree.
    pub is_current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    /// `HEAD` names this branch but the branch does not exist yet: `git
    /// init` done, nothing committed. Magit replaces its *entire* header
    /// block with one line there (`magit-insert-status-headers`'s
    /// `(if (magit-rev-verify "HEAD") … "In the beginning there was
    /// darkness")`), so this is not "the Head: line has no summary" - it
    /// is a different header, and the view needs to be told which.
    pub unborn: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub head_summary: Option<String>,
    pub upstream_summary: Option<String>,
    /// Whether the `Merge:` header should read `Rebase:` instead - Magit's
    /// own convention for a branch configured to rebase (rather than merge)
    /// when pulling. See `status::upstream_uses_rebase`.
    pub upstream_rebase: bool,
    pub push_remote: Option<String>,
    pub push_summary: Option<String>,
    pub tag: Option<String>,
}

/// A merge that is underway: which heads are being merged, and the commits
/// they bring in. Magit shows this directly under the header as
/// `Merging <heads> (N)`, and it is the only thing in the status buffer
/// that says a merge is in progress at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeState {
    /// Short names of every line in `MERGE_HEAD` - a branch name where one
    /// points at that commit, else an abbreviated sha. Plural because an
    /// octopus merge has several.
    pub heads: Vec<String>,
    /// Commits reachable from the merged head but not from `HEAD`.
    pub commits: Vec<Commit>,
}

/// One `git` invocation wagit ran, as magit's process buffer lists them:
/// the exit code, the command, and what it printed.
///
/// Magit renders this as `%3s ` (the code, red when non-zero) then the
/// command as a section heading, with the output as its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessEntry {
    pub code: i32,
    /// The command as run, e.g. `git fetch origin`.
    pub command: String,
    /// Everything it printed, both streams.
    pub output: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSnapshot {
    pub branch: Branch,
    /// `Some` only while a merge is unresolved.
    pub merging: Option<MergeState>,
    pub untracked: Vec<FileEntry>,
    pub unstaged: Vec<FileEntry>,
    pub staged: Vec<FileEntry>,
    pub recent_commits: Vec<Commit>,
    pub stashes: Vec<Stash>,
    pub recent_commits_heading: String,
    /// The other three of magit's four unpushed/unpulled sections;
    /// `recent_commits` above is `@{upstream}..`, the fourth.
    ///
    /// Only the commits, not their headings: those two are one decision for
    /// `recent_commits` (whether anything is unpushed picks both the range
    /// *and* the wording), while these three are plain formatting over
    /// `branch` and are built where the rows are. Empty when the section
    /// doesn't apply - magit omits an empty one, as it does every section.
    pub unpushed_to_push_remote: Vec<Commit>,
    pub unpulled_from_push_remote: Vec<Commit>,
    pub unpulled_from_upstream: Vec<Commit>,
}

/// Which namespace a refs-buffer row names, so the renderer can pick its
/// face without re-deriving it from the section the row happens to sit in.
/// Magit's `magit-ref-namespaces` does the same lookup by full refname.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

/// `magit-refs-show-commit-count`: which refs the refs buffer counts
/// against its focus ref, and so which get something in the focus column.
///
/// Magit ships `Off`, and the reference configuration does not change it -
/// each count is its
/// own `rev-list --count --left-right`, so turning them on is a real cost
/// per ref. `r` in the `y` popup cycles it, buffer-locally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RefCounts {
    #[default]
    Off,
    /// Magit's `t`: branches, local and remote - but not tags.
    Branches,
    All,
}

impl RefCounts {
    /// Whether a ref of this kind is counted. Magit's own test, which
    /// singles tags out: `(if (eq type 'tag) (eq … 'all) …)`.
    pub fn covers(self, kind: RefKind) -> bool {
        !matches!(
            (self, kind),
            (RefCounts::Off, _) | (RefCounts::Branches, RefKind::Tag)
        )
    }
}

/// One local branch in the refs buffer (`y`).
///
/// `ahead`/`behind` are `%(upstream:track)`'s counts - this branch against
/// *its own* upstream, printed as `1>`/`<1` beside the name. That is a
/// different question from the focus column's optional count, which
/// compares against the ref the whole buffer was opened on; conflating the
/// two is the easy mistake here, so they never share a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalRef {
    /// `None` when HEAD is detached. Magit pushes a `(detached)` pseudo-row
    /// in that case, and makes it a `commit` section rather than a `branch`
    /// one - it has no branch name to act on.
    pub name: Option<String>,
    pub is_head: bool,
    /// Short upstream name, e.g. `origin/main`.
    pub upstream: Option<String>,
    /// Git's `[gone]` - the upstream is configured but no longer exists.
    /// Magit prints the name in the error face rather than dropping it.
    pub upstream_gone: bool,
    pub ahead: u32,
    pub behind: u32,
    pub summary: String,
    /// The commit this branch points at. `RET` on the row is magit's
    /// `magit-visit-ref`, which with `magit-visit-ref-behavior` left at its
    /// default `nil` falls straight through to `magit-show-commit`.
    pub tip: String,
    /// This ref against the buffer's *focus* ref, as `(ahead, behind)` -
    /// magit's focus column. `None` when the buffer's verbosity excludes
    /// it, and the read then does not compute it at all.
    ///
    /// A different question from `ahead`/`behind` above, which are against
    /// this branch's own upstream. The two are drawn in different columns
    /// with opposite arrow conventions, so they never share a field.
    pub focus_count: Option<(u32, u32)>,
}

/// One remote's section of the refs buffer, headed
/// `Remote <name> (<url>)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRefs {
    pub name: String,
    /// `remote.<name>.url`, then `", "` and the pushurl when one is
    /// configured - magit prints both, since a remote can fetch and push
    /// from different places.
    pub url: String,
    pub branches: Vec<RemoteRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRef {
    /// The remote prefix stripped off, as magit shows it:
    /// `magit-refs-show-remote-prefix` defaults off because the remote's
    /// name is already in the heading above.
    pub name: String,
    /// Whether the remote's symbolic HEAD points at this branch. The `HEAD`
    /// ref itself is not a row - magit reads it only to mark the branch it
    /// names.
    pub is_head: bool,
    pub summary: String,
    pub tip: String,
    /// See [`LocalRef::focus_count`].
    pub focus_count: Option<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagRef {
    pub name: String,
    /// `git tag -n`'s second column: an annotated tag's own message, else
    /// the subject of the commit it points at.
    pub message: String,
    /// The commit the tag resolves to, an annotated tag peeled through.
    pub tip: String,
    /// See [`LocalRef::focus_count`]. `None` for a tag unless the buffer's
    /// verbosity is `All` - magit counts tags only there.
    pub focus_count: Option<(u32, u32)>,
}

/// One line of `git cherry -v <focus> <ref>`: a commit the ref has that
/// the focus does not.
///
/// `equivalent` is git's `-` rather than `+` - a commit whose *patch* is
/// already in the focus even though the commit itself is not. Magit paints
/// the two markers differently (`magit-cherry-equivalent` and
/// `magit-cherry-unmatched`), which is why the distinction is carried
/// rather than collapsed - though git 2.55 was measured *omitting* such a
/// commit rather than marking it, so `-` may never arrive in practice.
/// `magit-log-cherry-re` accepts both, and so does the parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CherryCommit {
    pub equivalent: bool,
    pub sha: String,
    pub summary: String,
    /// For the margin `magit-cherry-mode` draws. `git cherry -v` reports
    /// neither, so magit asks separately (`magit-rev-format "%aN%x00%ct"`)
    /// and only when the margin is on; wagit resolves them with the read,
    /// since a commit object lookup is what either way costs.
    ///
    /// The refs buffer shows no margin (`magit-refs-margin`'s INIT is
    /// nil), so these go unused there - one shape serves both buffers.
    pub author: String,
    pub date: i64,
}

/// `magit-clone`'s six visible switches, as the arguments a clone runs
/// with. Turning them into `git clone` argv is infra's job, as ever.
///
/// Magit's other five are absent because Doom hides them: `-S`, `-t` and
/// `>` are level 6, `-g`, `-l`, `-d`, `-e` level 7. Note `-s --shared`
/// *looks* hidden - its layout entry reads `("-s" "--shared" :level 7)` -
/// but `transient--parse-suffix` takes only the car and cadr of a
/// list-shaped argument, so that `:level` is silently discarded and the
/// row is visible.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloneArgs {
    /// `-B --single-branch`.
    pub single_branch: bool,
    /// `-n --no-tags`.
    pub no_tags: bool,
    /// `-o --origin=<name>`.
    pub origin: Option<String>,
    /// `-b --branch=<name>`: which branch HEAD ends up on.
    pub branch: Option<String>,
    /// `-s --shared`.
    pub shared: bool,
    /// `-h --no-hardlinks`.
    pub no_hardlinks: bool,
    /// What the popup's four `[Clone]` rows add on top: `--depth=1` for
    /// shallow, `--bare`, `--mirror`, or nothing for a regular clone.
    pub kind: CloneKind,
}

/// Which of magit's four `[Clone]` rows ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CloneKind {
    #[default]
    Regular,
    /// `s`, which magit gives `--depth=1` unless a prefix argument asks
    /// for another depth - and wagit has no prefix argument.
    Shallow,
    Bare,
    Mirror,
}

impl CloneKind {
    /// Whether the clone ends up with a worktree. Magit shows a status
    /// buffer either way; wagit cannot, `Repository::open` refusing a bare
    /// repository outright.
    pub fn has_worktree(self) -> bool {
        matches!(self, CloneKind::Regular | CloneKind::Shallow)
    }
}

/// The `y` popup's six arguments - magit's buffer-local
/// `magit-buffer-refs-args`, which it hands verbatim to `for-each-ref`
/// (for branches) and `git tag --list` (for tags).
///
/// The two `merged` pairs are separate fields because magit binds them as
/// four separate switches, and the popup has to round-trip exactly what is
/// toggled. **Magit lets `-m` and `-M` both be on, and git is then fatal**
/// (`--merged` with no value swallows the next argument, so
/// `--merged --merged=main` reports `malformed object name`). wagit reads
/// through gix rather than passing these to git, so there is no fatal to
/// reproduce: both predicates simply apply. That is a stated divergence,
/// not an oversight - refusing to answer would be worse than answering.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefArgs {
    /// `-c --contains=<rev>`: only refs whose history contains that commit.
    pub contains: Option<String>,
    /// `-m --merged`: only refs merged into HEAD.
    pub merged_head: bool,
    /// `-M --merged=<rev>`.
    pub merged: Option<String>,
    /// `-n --no-merged`: only refs *not* merged into HEAD.
    pub not_merged_head: bool,
    /// `-N --no-merged=<rev>`.
    pub not_merged: Option<String>,
    /// `-s --sort=<key>`. Magit's reader offers exactly four
    /// (`[-]committerdate`, `[-]authordate`) and accepts anything else;
    /// wagit implements those four and leaves refname order - which is
    /// `for-each-ref`'s own default - for any other value.
    pub sort: Option<String>,
}

/// One gitlink recorded in the superproject's index - magit's
/// `magit-list-module-paths`, which is `git ls-files --stage` filtered to
/// mode `160000`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submodule {
    /// Relative to the superproject's root, which is how every
    /// `git submodule` subcommand names one.
    pub path: String,
    /// Whether the module has a working directory - magit's
    /// `magit-module-worktree-p`, which is simply a `.git` inside it.
    /// Half the popup's rows are offered only populated modules and half
    /// only unpopulated ones.
    pub populated: bool,
}

/// `magit-submodule`'s seven switches.
///
/// **Each row passes only a subset**, which magit does with
/// `magit-submodule-arguments`' filter list rather than by having separate
/// switches - so `Populate` sees only `--recursive` even when `--force` is
/// toggled. Reproducing that filtering is what keeps a row from quietly
/// taking an argument magit never gives it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SubmoduleArgs {
    pub force: bool,
    pub recursive: bool,
    pub no_fetch: bool,
    pub checkout: bool,
    pub rebase: bool,
    pub merge: bool,
    pub remote: bool,
}

/// What a diff buffer is showing, as `W s` needs to re-run it - magit's
/// `magit-patch-save` writes `git diff`'s own text, so the *query* is what
/// it saves rather than the rows on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchSource {
    Range { from: String, to: String },
    Commit(String),
    Unstaged,
    Staged,
    Worktree,
    Stash(u32),
}

/// `magit-patch-create`'s visible arguments.
///
/// Its `[Mail arguments]` group is entirely level 6, so Doom shows an
/// empty group and wagit shows none. The `[Diff arguments]` group *shares*
/// `magit-diff`'s own infixes, which is why `-M`/`-C`/`--diff-algorithm=`
/// appear here as live even though the `d` popup leaves them dim: there
/// they would need gix rewrite tracking, here they are flags on a
/// `git format-patch` that wagit shells out to anyway.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatchCreateArgs {
    pub base: Option<String>,
    pub reroll_count: Option<String>,
    pub range_diff: Option<String>,
    pub subject_prefix: Option<String>,
    pub rfc: bool,
    pub cover_letter: bool,
    pub output_directory: Option<String>,
    pub context: Option<String>,
    pub detect_renames: Option<String>,
    pub detect_copies: Option<String>,
    pub diff_algorithm: Option<String>,
    pub files: Vec<String>,
}

/// `magit-am`'s seven visible switches.
///
/// `--gpg-sign` and `--signoff` have no field: they are levels 5 and 6,
/// which Doom hides - the same pair already absent from cherry-pick and
/// revert.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AmArgs {
    /// `-3 --3way`, which magit's prefix starts **on** (`:value '("--3way")`).
    pub three_way: bool,
    /// `-p<n>`: how many leading path components to strip.
    pub strip: Option<String>,
    pub scissors: bool,
    pub keep: bool,
    pub keep_non_patch: bool,
    pub committer_date_is_author_date: bool,
    pub ignore_date: bool,
}

/// `magit-patch-apply`'s three switches - its own nested prefix, reached
/// from `w a` and `W a` alike.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ApplyArgs {
    /// `-i --index`.
    pub index: bool,
    /// `-c --cached`.
    pub cached: bool,
    /// `-3 --3way`.
    pub three_way: bool,
}

/// The two subtree popups' switches, as `git subtree` takes them.
///
/// `--prefix=` is not here: magit strips it out of the argument list
/// (`magit-subtree-arguments`) and passes it separately right after the
/// subcommand, because every row needs one whether the switch was set or
/// not - if it was not, the row prompts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubtreeArgs {
    /// Import: `-m --message=`.
    pub message: Option<String>,
    /// Import: `-s --squash`.
    pub squash: bool,
    /// Export: `-a --annotate=`.
    pub annotate: Option<String>,
    /// Export: `-b --branch=`.
    pub branch: Option<String>,
    /// Export: `-o --onto=`.
    pub onto: Option<String>,
    /// Export: `-i --ignore-joins`.
    pub ignore_joins: bool,
    /// Export: `-j --rejoin`.
    pub rejoin: bool,
}

/// `magit-notes`' arguments, as far as the rows wagit runs need them.
///
/// `--ref=` is `-r` "Manipulate ref", which `magit-notes-read-args`
/// extracts for edit and remove; `--strategy=` is `-s`, a fixed set of
/// values (its key comes from `:shortarg`, which is why a layout dump
/// prints that column blank).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotesArgs {
    pub notes_ref: Option<String>,
    pub strategy: Option<String>,
    pub dry_run: bool,
}

/// The cherry buffer's whole content - magit's `magit-cherry-mode`,
/// opened by `Y`. Two header lines and one section.
///
/// `head` and `upstream` are the two branches it was opened on, in
/// `git cherry <upstream> <head>`'s own sense: the commits listed are
/// `head`'s that `upstream` does not have.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CherryListing {
    pub head: String,
    pub head_summary: String,
    pub upstream: String,
    pub upstream_summary: String,
    pub commits: Vec<CherryCommit>,
}

/// Everything the refs buffer shows - magit's `magit-refs-mode`, opened by
/// `y`. Three kinds of section in `magit-refs-sections-hook`'s own order:
/// local branches, then one per remote, then tags.
///
/// Which ref the buffer is *compared against* is not here: that is the
/// query rather than the answer, and lives on the buffer beside this, the
/// way a diff buffer keeps its `DiffQuery`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefListing {
    pub locals: Vec<LocalRef>,
    pub remotes: Vec<RemoteRefs>,
    pub tags: Vec<TagRef>,
}
