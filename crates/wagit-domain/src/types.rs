/// Mirrors `git status --porcelain`'s conflict codes (`DD`/`AU`/`UD`/`UA`/
/// One lane colour from git's `--color` graph output.
///
/// git wraps each lane character in its own SGR pair and cycles through a
/// fixed palette (`column_colors_ansi` in `graph.c`): red, green, yellow,
/// blue, magenta, cyan, then the bold six. **The assignment follows the
/// lane, not the column** - a merge that frees a lane skips a colour, so
/// a graph three columns wide can be green/blue/green. Colouring by column
/// index would be approximately right, which is the one outcome this
/// repo's rule forbids.
///
/// Modelled as git's own six plus a bold flag rather than twelve named
/// variants, because that is what the escape says: `ESC[31m` and
/// `ESC[1;31m` differ by the bold parameter alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphColor {
    /// The SGR foreground code, `31`-`36`.
    pub ansi: u8,
    pub bold: bool,
}

/// The graph columns git drew to the left of a row, and each character's
/// colour when `--color` is on.
///
/// `text` is the art as it has always been - deliberately, so every reader
/// that measures or pads it is untouched by colour arriving. `colors` is
/// one entry per **character** of `text` and is empty when the log was
/// read without `--color`, which is the state every graph was in before
/// `-c` went live.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphArt {
    pub text: String,
    colors: Vec<Option<GraphColor>>,
}

impl GraphArt {
    /// Art with no colour, which is what a log read without `--color`
    /// produces and what every non-log caller passes.
    pub fn plain(text: impl Into<String>) -> Self {
        GraphArt {
            text: text.into(),
            colors: Vec::new(),
        }
    }

    pub fn coloured(text: String, colors: Vec<Option<GraphColor>>) -> Self {
        debug_assert_eq!(
            text.chars().count(),
            colors.len(),
            "one colour per character or none at all"
        );
        GraphArt { text, colors }
    }

    /// The art split into runs sharing a colour, which is what a renderer
    /// wants: one span per run rather than one per character.
    ///
    /// A single uncoloured run when `colors` is empty, so a caller needs no
    /// branch for the uncoloured case.
    pub fn runs(&self) -> Vec<(String, Option<GraphColor>)> {
        if self.colors.is_empty() {
            return vec![(self.text.clone(), None)];
        }
        let mut runs: Vec<(String, Option<GraphColor>)> = Vec::new();
        for (ch, colour) in self.text.chars().zip(self.colors.iter().copied()) {
            match runs.last_mut() {
                Some((text, last)) if *last == colour => text.push(ch),
                _ => runs.push((ch.to_string(), colour)),
            }
        }
        runs
    }
}

/// Art from a bare string is uncoloured, which is what every caller
/// outside the `--color` path means by one.
impl<T: Into<String>> From<T> for GraphArt {
    fn from(text: T) -> Self {
        GraphArt::plain(text)
    }
}

/// Compared against a plain string by its *text*: the art is what a
/// reader means, and a test that names the columns should not have to
/// name their colours as well.
impl PartialEq<str> for GraphArt {
    fn eq(&self, other: &str) -> bool {
        self.text == other
    }
}

impl std::ops::Deref for GraphArt {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Display for GraphArt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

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

/// A hunk's four line numbers, as one value.
///
/// They travel together everywhere they go, and from #135 they travel into
/// the row model as well, where they identify a hunk across a rebuild the
/// way a path identifies a file. That is magit's own identity for one: a
/// hunk section's `magit-section-ident` is `(hunk nil (1 4) (1 4))` under
/// `(file . "a.txt")`, dumped from Magit 4.6.0 - the two ranges, not an
/// ordinal, because staging an earlier hunk renumbers the ones after it.
///
/// `Hash` and `Copy` are what a fold key wants; `Hunk` itself is neither,
/// carrying its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HunkRanges {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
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
    /// This hunk's four line numbers as one value - see [`HunkRanges`].
    pub fn ranges(&self) -> HunkRanges {
        HunkRanges {
            old_start: self.old_start,
            old_count: self.old_count,
            new_start: self.new_start,
            new_count: self.new_count,
        }
    }

    /// Git's own spelling, which magit renders verbatim.
    ///
    /// Two rules, both from `xdiff/xemit.c`'s `xdl_emit_hunk_hdr`. The
    /// count is **omitted when it is 1**, so a one-line change reads
    /// `@@ -5 +5 @@` rather than `@@ -5,1 +5,1 @@`. And a side whose count
    /// is **zero has its start decremented** - `if (!c1) s1--; if (!c2)
    /// s2--;` - so a pure deletion reads `@@ -2 +1,0 @@` and a pure
    /// insertion `@@ -2,0 +3 @@`: the number names the line the gap sits
    /// *after*, there being no line inside it to name.
    ///
    /// **That second rule was missing until 2026-08-31**, and it was wrong
    /// on every zero-count hunk wagit drew - which at `-U0` is most of
    /// them. Found by fuzzing wagit's headers against `git diff`'s over
    /// ~1600 generated pairs while chasing an unrelated
    /// `--function-context` bug: the plain (no-`-W`) diff mismatched git
    /// on 278 of them, and every one was this.
    pub fn header(&self) -> String {
        fn side(start: u32, count: u32) -> String {
            match count {
                // The start moves back; the `,0` still prints.
                0 => format!("{},0", start.saturating_sub(1)),
                1 => start.to_string(),
                _ => format!("{start},{count}"),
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

/// One of old-style `git merge-tree`'s status lines - the eight
/// `magit-diff-conflict-headline-re` matches, in the order merge-tree.c
/// defines them.
///
/// Magit renders these itself rather than through a `ChangeKind`: the word
/// before the path is its own (`changed`, `removed`, `merged` - not
/// `modified`/`deleted`), and the status line is repeated after the path in
/// parentheses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStatus {
    Merged,
    AddedInRemote,
    AddedInBoth,
    AddedInLocal,
    RemovedInBoth,
    ChangedInBoth,
    RemovedInLocal,
    RemovedInRemote,
}

impl MergeStatus {
    /// merge-tree's own line, which is also how it is matched.
    pub fn line(self) -> &'static str {
        match self {
            MergeStatus::Merged => "merged",
            MergeStatus::AddedInRemote => "added in remote",
            MergeStatus::AddedInBoth => "added in both",
            MergeStatus::AddedInLocal => "added in local",
            MergeStatus::RemovedInBoth => "removed in both",
            MergeStatus::ChangedInBoth => "changed in both",
            MergeStatus::RemovedInLocal => "removed in local",
            MergeStatus::RemovedInRemote => "removed in remote",
        }
    }

    pub fn from_line(line: &str) -> Option<MergeStatus> {
        [
            MergeStatus::Merged,
            MergeStatus::AddedInRemote,
            MergeStatus::AddedInBoth,
            MergeStatus::AddedInLocal,
            MergeStatus::RemovedInBoth,
            MergeStatus::ChangedInBoth,
            MergeStatus::RemovedInLocal,
            MergeStatus::RemovedInRemote,
        ]
        .into_iter()
        .find(|status| status.line() == line)
    }

    /// The word before the path, from magit's own `pcase-exhaustive`.
    /// Three of these are unique to this buffer: an ordinary diff says
    /// `modified`/`deleted` where merge-tree's washer says `changed`/
    /// `removed`.
    pub fn word(self) -> &'static str {
        match self {
            MergeStatus::Merged => "merged",
            MergeStatus::AddedInRemote | MergeStatus::AddedInBoth | MergeStatus::AddedInLocal => {
                "new file"
            }
            MergeStatus::RemovedInBoth
            | MergeStatus::RemovedInLocal
            | MergeStatus::RemovedInRemote => "removed",
            MergeStatus::ChangedInBoth => "changed",
        }
    }

    /// magit's `long-status`, repeated after the path as ` (…)`. `merged`
    /// alone has none: its washer sets `long-status` to nil, since the
    /// word already says everything.
    pub fn long(self) -> Option<&'static str> {
        (self != MergeStatus::Merged).then(|| self.line())
    }
}

/// One file of a merge preview (`m p`), which is not a `FileEntry`: its
/// status is merge-tree's rather than a working-tree change kind, and
/// there is nothing to stage or discard - the merge has not happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePreviewFile {
    pub status: MergeStatus,
    pub path: String,
    /// magit's `orig`, the "our" side's name - kept only when it differs
    /// from the path, which is what makes the heading read `old -> new`.
    pub old_path: Option<String>,
    pub hunks: Vec<Hunk>,
}

/// How alike two files have to be before git calls one a rename or a copy
/// of the other - the optional number `-M`/`-C` carry.
///
/// `Default` is the bare switch, which is git's own 50%.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Similarity {
    #[default]
    Default,
    /// `-M90`, i.e. 90% alike.
    Percent(u32),
}

impl Similarity {
    /// As gix wants it: a fraction of one.
    pub fn fraction(self) -> f32 {
        match self {
            Similarity::Default => 0.5,
            Similarity::Percent(percent) => percent as f32 / 100.0,
        }
    }
}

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
///
/// Two readers, deliberately one type: the revision buffer's `Follows:`
/// line, and the status header's `Tag:`/`Tags:` line
/// (`magit-insert-tags-header`), which asks the same question of `HEAD`
/// and of the tag ahead of it. Magit renders both the same way, count in
/// parentheses and dropped at zero.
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
    /// The nearest tag that contains this commit, and how many commits are
    /// in that tag but not in this one.
    ///
    /// The two halves come from two commands: the *name* is
    /// `describe --contains` with its `~N`/`^0` suffix stripped, and the
    /// *count* is `rev-list --count --left-right <tag>...<rev>` - not that
    /// suffix, which is only a first-parent distance (#149). So this shares
    /// [`TagDistance`] with `follows` but is not read the same way.
    pub precedes: Option<TagDistance>,
    /// The complete message, summary and body - a log row shows only the
    /// summary.
    pub message: String,
    /// `=g --show-signature`'s own block, when `DiffArgs::show_signature`
    /// asked for it and the commit has a signature to report at all -
    /// `None` for an unsigned commit (git 2.55 prints nothing under
    /// `--show-signature` there, matching what `magit-diff-wash-signature`
    /// deletes when it *does* see one: an empty section either way).
    pub signature: Option<SignatureBlock>,
    /// Empty for a merge commit, which magit renders as "(empty)".
    pub diff: Vec<FileEntry>,
}

/// `git show --show-signature`'s `gpg:`-prefixed lines, for the revision
/// buffer's `(signature)` section (#74).
///
/// Ported from `magit-diff-wash-signature`: real Magit scans every
/// `gpg: ` line, and whichever one starts "Good signature from" or
/// "Can't check signature" becomes the section's *heading* - inserted a
/// second time at the top, verbatim including its own "gpg: " prefix,
/// with the section folded shut by default. The original run of lines
/// stays where it was, now the section's (hidden) body. `heading` is
/// that hoisted line; when neither pattern matches, real Magit's title
/// stays nil (the section renders with no heading emphasis at all) where
/// wagit uses the first line instead, so the section stays foldable in a
/// row model that has no "headerless section" shape - a presentation
/// divergence with no git command behind it either way.
///
/// `good` is the *same* pattern match that chose `heading`, carried
/// alongside it rather than re-derived from `heading`'s text further up
/// the stack - `wagit_git::signature::parse` is the one place that reads
/// git's own wording, and a second `starts_with` check on the hoisted
/// text elsewhere would be a second copy of that decision, exactly the
/// kind of split this codebase has been burned by before (`%G?`'s
/// `signatures_survive`, the log graph's colour-by-column near-miss).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureBlock {
    pub heading: String,
    /// Whether `heading` is the "Good signature from" line - real Magit's
    /// `magit-signature-good` face. `false` covers both "Can't check
    /// signature" (`(italic bold)` in real Magit) and an unrecognised
    /// message (no face at all there); wagit does not distinguish those
    /// two further, since neither carries one of magit's seven signature
    /// colours.
    pub good: bool,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub summary: String,
    /// git's `%G?` verdict, when the log was read with `=S`.
    ///
    /// `None` means the field was not asked for - magit only adds `%G?` to
    /// its format when the switch is on, gpg per commit being the cost the
    /// 256-commit limit exists for. Distinct from
    /// `Some(SignatureStatus::None)`, which is git saying there is no
    /// signature.
    ///
    /// Named `SignatureStatus` because [`Signature`] above is already an
    /// authorship pair - a different thing that shares git's word.
    pub signature: Option<SignatureStatus>,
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
    /// The three numbers `magit-log-margin-show-shortstat` puts in the
    /// margin in place of the author and age (`L x`), resolved with this
    /// read rather than while drawing.
    ///
    /// `None` means the shortstat margin was not asked for - the same
    /// "field not requested" sense [`Self::signature`] carries, and for
    /// the same reason: it is one `git show --shortstat` per commit, which
    /// is the cost magit's own docstring calls "experimental and rather
    /// slow". Magit gets away with resolving it lazily because it washes a
    /// buffer once; wagit rebuilds every row every frame, so a per-commit
    /// read there would run on each keystroke. The cherry buffer already
    /// set this precedent for its own author and date.
    ///
    /// `Some(None)` is a commit git reported no shortstat for at all - an
    /// empty commit - which magit renders as a blank margin.
    pub shortstat: Option<Option<ShortStat>>,
}

/// `git show --format= --shortstat`'s three numbers, for the log margin's
/// shortstat style (`magit-log-format-shortstat-margin`).
///
/// The counts are optional because git *omits* a clause rather than
/// printing zero for it, and prints a literal zero in at least one real
/// case (a mode-only change) - two states magit renders differently. See
/// `wagit_git::shortstat::parse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortStat {
    pub files: u32,
    pub insertions: Option<u32>,
    pub deletions: Option<u32>,
}

/// One row of a reflog buffer - `magit-reflog-mode`, whose read is
/// `git reflog show --format=%h%x00%aN%x00%gd%x00%gs --date=raw`.
///
/// Flat rather than a [`Commit`] plus an action, though magit makes each
/// row a `commit` section: this read fills neither `decoration` (its
/// format asks for no `%d`) nor a summary that means the same thing - the
/// message here is what is left of `%gs` once its action prefix is taken
/// off, which is `crate::reflog`'s rule rather than git's `%s`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReflogEntry {
    /// Abbreviated, as `%h` gives it.
    pub sha: String,
    /// The action column, already reduced to what magit prints - see
    /// [`crate::reflog::split`].
    pub action: String,
    /// The rest of `%gs`, after the action prefix.
    pub summary: String,
    /// For the margin, as a log row's author is.
    pub author: String,
    /// Seconds since the epoch, read out of `%gd`'s own `@{...}` payload,
    /// which `--date=raw` fills with `<seconds> <timezone>`.
    ///
    /// The timezone is dropped, and that *is* magit's behaviour rather
    /// than a simplification of it: its own conversion
    /// (`magit-log-wash-rev`, magit-log.el:1517) tests the date against
    /// `\`\([^ ]\) \+\(..\)\(..\)`, whose first group is a single
    /// non-space character followed by a space - which a raw date never
    /// matches (checked in a live Emacs: the match is nil). The value
    /// therefore reaches the margin as a string, where `string-to-number`
    /// reads the seconds off the front and stops at the space.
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
///
/// Not `Copy` since `--` arrived: the pathspec is owned strings. Every
/// call site already passes it by reference, so this cost nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffArgs {
    /// `-U`, magit's "Context lines".
    pub context: u32,
    /// `-M`, magit's "Detect renames" - a `transient-option` with
    /// `:allow-empty t`, so it is either unset, set bare, or set to a
    /// similarity percentage.
    ///
    /// **Unset is not "off".** Magit passes no `-M` then, and git falls
    /// back to `diff.renames`, which has defaulted to on since 2.9 - so
    /// the switch raises or lowers a threshold rather than turning the
    /// feature on.
    pub renames: Option<Similarity>,
    /// `-C`, "Detect copies", which git documents as implying `-M`.
    pub copies: Option<Similarity>,
    /// `-w`/`-b`, magit's "Ignore all whitespace"/"Ignore whitespace
    /// changes".
    pub whitespace: Whitespace,
    /// `--`, magit's "Limit to files" (`magit:--`, a `transient-files`
    /// multi-value argument read through `magit-read-files`). Empty means
    /// no limit, which is the unset state transient itself uses.
    ///
    /// This limits which *files* a diff lists, never which hunks a listed
    /// file shows - `git diff -- <path>` narrows the entry list and leaves
    /// each surviving entry whole - so it is applied to the produced
    /// entries rather than pushed down into the hunk computation.
    pub paths: Vec<String>,
    /// `-s --stat`, magit's "Show stats". **Defaults to on**, which is
    /// unusual for a switch and is magit's doing: `--stat` is in
    /// `magit-diff-mode`'s and `magit-revision-mode`'s
    /// `magit-diff-default-arguments`, and `magit-diff--get-value` falls
    /// back to those when no transient value has been saved.
    ///
    /// **Two** of magit's four diff modes carry no `--stat` in their
    /// defaults - `magit-merge-preview-mode` and `magit-stash-mode` - and
    /// in wagit neither buffer consults this field at all, for two
    /// different reasons: the merge preview has its own node builder, and
    /// a stash's three sections are built before the diffstat branch is
    /// reached. A stash is doubly covered besides, `magit-stash-show`
    /// deleting `--stat` from whatever the cascade returned. This said
    /// "the one buffer" until the four mode defaults were dumped side by
    /// side (#106).
    pub stat: bool,
    /// `-i --ignore-submodules=` (#71). `None` is transient's own unset
    /// state - git's real default for a bare `git diff` with no flag at
    /// all, confirmed to behave exactly like `Some(Untracked)` (see
    /// `IgnoreSubmodules`'s own doc comment), so `limit`'s filter treats
    /// the two identically rather than needing a fourth "unset" case of
    /// its own.
    pub ignore_submodules: Option<IgnoreSubmodules>,
    /// `=g --show-signature` (#74). Only consulted by
    /// `wagit_git::revision::commit_detail`: it is a fact about *the
    /// commit* (does its GPG/SSH signature verify), which no plain
    /// worktree/staged/unstaged/range diff has one of - `git diff` itself
    /// does not accept the flag meaningfully outside a commit-bearing
    /// read, and wagit's own tree-to-tree diffs never shell out to ask.
    pub show_signature: bool,
    /// `-X --diff-merges=` (#73). `None` is transient's unset state, which
    /// is git's own default and magit's `[u]nspecified`: a merge gets no
    /// diff, which is what `git show` does and therefore what magit shows.
    /// Consulted by `wagit_git::revision::commit_detail` alone, the same
    /// scope `show_signature` has and for the same reason - it is a fact
    /// about *a commit with several parents*, which no worktree, staged,
    /// unstaged or range diff has one of.
    pub diff_merges: Option<DiffMerges>,
    /// `-W --function-context` (#72). Extends every hunk to cover its
    /// enclosing function, per `xdiff/xemit.c`'s `XDL_EMIT_FUNCCONTEXT`
    /// logic - see `wagit_git::diff::function_context` for what is and
    /// is not ported: git's per-language `userdiff.c` table (`cpp`,
    /// `python`, ...) is reachable **only** through an explicit
    /// `.gitattributes diff=<name>` entry (checked live: an unconfigured
    /// `.py` file gets the same treatment as an unknown extension), which
    /// wagit does not read at all - so only git's own *default* fallback
    /// (`def_ff`: a line is a function boundary iff its first byte is
    /// ASCII-alphabetic, `_`, or `$`) is implemented. That default is what
    /// every diff in a repository with no such attributes actually uses,
    /// which is the common case.
    pub function_context: bool,
    /// Which algorithm groups the changed lines - git's `diff.algorithm`,
    /// overridable per-diff by `--diff-algorithm=`.
    ///
    /// **The resolved value, not the switch.** Magit passes no
    /// `--diff-algorithm` unless the `d` popup's `-A` is set, so git falls
    /// back to `diff.algorithm` and then to its built-in `myers`. wagit has
    /// no config of its own to read this from, so the port fills it in from
    /// the repository before every read; [`Default`] is the built-in, which
    /// is what a repository setting nothing gets.
    ///
    /// Never set by a caller - [`DiffArgs::requested_algorithm`] is where
    /// `-A` puts its answer, and the port resolves the two together.
    pub algorithm: DiffAlgorithm,
    /// `-A --diff-algorithm=` as the row set it, in git's own spelling and
    /// **not yet parsed** (#109).
    ///
    /// The *request*, where [`DiffArgs::algorithm`] is the answer - the
    /// same split `DiffQuery`/`DiffSubject` draws, and it exists for one
    /// reason: `patience` is a value magit offers and `imara_diff` cannot
    /// produce, so reading it has to be able to *fail*. A parsed
    /// [`DiffAlgorithm`] could not carry it (that enum is "what wagit can
    /// produce"), and the popup layer that reads the row cannot return an
    /// error. Keeping the raw string lets one function - `wagit-git`'s
    /// `algorithm_from` - parse and refuse for both sources.
    ///
    /// `None` means the row is unset, which leaves `diff.algorithm` in
    /// charge; a value here **outranks** it, as git's own
    /// `--diff-algorithm=` outranks the config.
    pub requested_algorithm: Option<String>,
}

/// `-i --ignore-submodules=`'s three values (`magit-diff-select-ignore-
/// submodules`'s own `u`/`d`/`a` char-case). git's ladder, in the order
/// magit offers it: `Untracked` hides a submodule whose only local
/// change is untracked content; `Dirty` also hides one with tracked
/// modifications, leaving only a changed *commit pointer* visible;
/// `All` hides a changed submodule outright, pointer included.
///
/// **Checked against real `git diff --ignore-submodules=<mode>`, not
/// assumed** (a submodule with only untracked content, one with a
/// tracked-file modification, and one whose recorded commit itself
/// moved, each diffed under all three values, in both a worktree-
/// involving comparison and a `--cached`, i.e. index-vs-HEAD, one): a
/// changed pointer survives every value except `All`. `Untracked` and
/// `Dirty` diverge from each other, and from an unset flag, *only* by
/// whether a `-dirty` suffix is appended to an otherwise-unchanged
/// pointer - and that suffix is **git's own worktree-vs-index/HEAD
/// presentation, confirmed to never appear in a `--cached` comparison
/// even when the worktree is additionally dirty on top of an already-
/// staged pointer bump** (`wagit-git/tests/submodule.rs`'s
/// `a_staged_pointer_bump_shows_no_dirty_suffix_...` pins this against
/// real git, not just this crate's own code). So the only two places a
/// `-dirty` suffix *could* reach wagit's own reads are `diff_staged`
/// (ruled out empirically, as above) and `diff_worktree`/
/// `diff_unstaged` (ruled out structurally:
/// `wagit_git::status::worktree_change_kind`'s own
/// `SubmoduleModification => None` arm excludes a locally-dirty
/// submodule from producing an entry at all there - a pre-existing,
/// unrelated exclusion, not one this ticket added to make the claim
/// hold). `commit_diff`/`diff_range` are tree-to-tree and never touch a
/// worktree in the first place. So for every gitlink entry wagit's diff
/// machinery can actually produce, across every one of its own reads,
/// `Untracked` and `Dirty` behave identically to unset - not an
/// approximation of the missing case, but the exact answer given what
/// data exists to filter. `DiffArgs::limit` is where this is applied;
/// see its own comment for the filter itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreSubmodules {
    Untracked,
    Dirty,
    All,
}

/// `-X --diff-merges=`'s four settable values, in
/// `magit-diff-select-merges`' own order. Its fifth answer,
/// `[u]nspecified`, returns nil and so *unsets* the option rather than
/// naming a value - which is why this enum has four variants and
/// [`DiffArgs::diff_merges`] is an `Option` of it.
///
/// **Every value was checked against real `git show --diff-merges=<v>` on
/// a merge commit, not read off the documentation** - `Combined` and
/// `DenseCombined` in particular look interchangeable until a merge is
/// built that separates them, since both print `@@@` headers with one
/// prefix column per parent and agree on every simple case. The
/// difference is per-*hunk*: `DenseCombined` omits a hunk whose result
/// matches one parent exactly, where `Combined` keeps it. Demonstrated on
/// a merge carrying two distant regions - one resolved by hand (both keep
/// it) and one taken cleanly from the second parent (`-c` shows it, `--cc`
/// does not).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffMerges {
    /// `off` - no diff for a merge, which is what an unset flag already
    /// does. Kept as its own value because magit offers it as one: it is
    /// how you *undo* a `first-parent` set earlier in the same popup
    /// without going through `[u]nspecified`, and git accepts it too.
    Off,
    /// `first-parent` - an ordinary two-way diff against parent 1.
    FirstParent,
    /// `combined` (git's `-c`).
    Combined,
    /// `dense-combined` (git's `--cc`).
    DenseCombined,
}

impl DiffMerges {
    /// The literal git reads after `--diff-merges=`.
    pub fn as_git_value(self) -> &'static str {
        match self {
            DiffMerges::Off => "off",
            DiffMerges::FirstParent => "first-parent",
            DiffMerges::Combined => "combined",
            DiffMerges::DenseCombined => "dense-combined",
        }
    }

    /// The inverse, for the popup reading an answer back off its picker.
    pub fn from_git_value(value: &str) -> Option<Self> {
        [
            DiffMerges::Off,
            DiffMerges::FirstParent,
            DiffMerges::Combined,
            DiffMerges::DenseCombined,
        ]
        .into_iter()
        .find(|mode| mode.as_git_value() == value)
    }
}

/// The three of git's five `diff.algorithm` values wagit can actually
/// produce.
///
/// git takes `default|myers|minimal|patience|histogram`; `imara_diff`
/// implements `Myers`, `MyersMinimal` and `Histogram`. `default` is a
/// spelling of `myers` rather than a fourth behaviour, so the only value
/// with no representation here is `patience` - the same gap that keeps the
/// `d` popup's `-A --diff-algorithm=` row dim.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiffAlgorithm {
    /// git's built-in default, and what `default` and an unset
    /// `diff.algorithm` both mean.
    #[default]
    Myers,
    /// `minimal`: Myers spending extra work to find the smallest diff.
    Minimal,
    /// `histogram`.
    Histogram,
}

impl DiffArgs {
    /// Resolves [`DiffArgs::algorithm`] against the repository the diff is
    /// being read from.
    ///
    /// Called by the port beside [`DiffArgs::limit`] and for the same
    /// reason: both are per-read adaptations that every producer must get,
    /// so they are applied once at the boundary rather than remembered
    /// separately in each one.
    #[must_use]
    pub fn with_algorithm(mut self, algorithm: DiffAlgorithm) -> Self {
        self.algorithm = algorithm;
        self
    }

    /// Whether a path survives the `--` limit. A pathspec with no entries
    /// admits everything, matching transient's unset state.
    ///
    /// Magit hands its list to git as a literal pathspec. wagit compares
    /// by path prefix on a component boundary, which is git's own
    /// behaviour for the plain (non-glob, non-magic) pathspecs
    /// `magit-read-files` can produce: it completes over
    /// `magit-list-files`, so every candidate is a real tracked path, and
    /// naming a directory includes what is under it.
    pub fn includes(&self, path: &str) -> bool {
        self.paths.is_empty()
            || self.paths.iter().any(|spec| {
                let spec = spec.trim_end_matches('/');
                path == spec
                    || path
                        .strip_prefix(spec)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
    }

    /// The same limit over a produced entry list, plus `-i`'s own filter
    /// (#71) - applied together since both narrow the same list at the
    /// same port boundary (`wagit-git`'s `service/diff.rs`/`stash.rs`).
    pub fn limit(&self, entries: Vec<FileEntry>) -> Vec<FileEntry> {
        entries
            .into_iter()
            .filter(|entry| self.includes(&entry.path) && self.keeps_gitlink(entry))
            .collect()
    }

    /// Whether a gitlink entry survives `-i --ignore-submodules=` - see
    /// [`IgnoreSubmodules`]'s own doc comment for why `Untracked`/`Dirty`
    /// have nothing to filter differently from unset given what wagit's
    /// diff machinery can actually produce. `All` is the one value with
    /// an observable effect: it drops every gitlink entry outright.
    fn keeps_gitlink(&self, entry: &FileEntry) -> bool {
        entry.mode != EntryMode::Gitlink || self.ignore_submodules != Some(IgnoreSubmodules::All)
    }
}

impl Default for DiffArgs {
    fn default() -> Self {
        DiffArgs {
            context: 3,
            whitespace: Whitespace::Significant,
            // Neither switch set, which leaves git's own `diff.renames`
            // in charge - see the fields.
            renames: None,
            copies: None,
            paths: Vec::new(),
            // See the field: on is magit's default, not a wagit choice.
            stat: true,
            ignore_submodules: None,
            show_signature: false,
            diff_merges: None,
            function_context: false,
            requested_algorithm: None,
            // git's built-in, which is what an unset `diff.algorithm`
            // means. Every read through the port replaces it with what the
            // repository actually says - see `DiffArgs::with_algorithm`.
            algorithm: DiffAlgorithm::default(),
        }
    }
}

#[cfg(test)]
mod diff_args_tests {
    use super::DiffArgs;

    fn spec(paths: &[&str]) -> DiffArgs {
        DiffArgs {
            paths: paths.iter().map(|p| p.to_string()).collect(),
            ..DiffArgs::default()
        }
    }

    /// `includes` carries the unset rule itself. `limit` no longer
    /// short-circuits on an empty pathspec (#71 gave it a second filter
    /// to apply regardless), so this is `includes`'s own contract now
    /// rather than a guard `limit` could otherwise skip past.
    #[test]
    fn an_empty_pathspec_admits_every_path() {
        assert!(spec(&[]).includes("anything/at/all.rs"));
    }

    /// A directory names what is under it, and only on a component
    /// boundary - `src` must not swallow `srcfile.txt`.
    #[test]
    fn a_directory_matches_on_a_component_boundary() {
        let limit = spec(&["src"]);
        assert!(limit.includes("src/a.rs"));
        assert!(limit.includes("src"));
        assert!(!limit.includes("srcfile.txt"));
        assert!(!limit.includes("other/src.rs"));
    }

    /// A trailing slash is the same pathspec - `magit-read-files`
    /// completes over `magit-list-files`, and a directory candidate can
    /// arrive either way.
    #[test]
    fn a_trailing_slash_names_the_same_directory() {
        assert!(spec(&["src/"]).includes("src/a.rs"));
    }
}

#[cfg(test)]
mod ignore_submodules_tests {
    use super::{ChangeKind, DiffArgs, EntryMode, FileEntry, IgnoreSubmodules};

    fn gitlink(path: &str) -> FileEntry {
        FileEntry {
            path: path.to_string(),
            old_path: None,
            kind: ChangeKind::Modified,
            mode: EntryMode::Gitlink,
            hunks: Vec::new(),
        }
    }

    fn regular(path: &str) -> FileEntry {
        FileEntry {
            path: path.to_string(),
            old_path: None,
            kind: ChangeKind::Modified,
            mode: EntryMode::Regular,
            hunks: Vec::new(),
        }
    }

    fn args(ignore: Option<IgnoreSubmodules>) -> DiffArgs {
        DiffArgs {
            ignore_submodules: ignore,
            ..DiffArgs::default()
        }
    }

    /// `#71`'s own finding: the only value with an observable effect on a
    /// gitlink entry is `All` - `Untracked`/`Dirty` have nothing to
    /// filter that isn't already filtered by unset, since wagit's diff
    /// machinery only ever produces a gitlink entry for a *changed
    /// pointer*, which every value but `All` shows.
    #[test]
    fn only_all_drops_a_gitlink_entry() {
        for ignore in [
            None,
            Some(IgnoreSubmodules::Untracked),
            Some(IgnoreSubmodules::Dirty),
        ] {
            assert_eq!(
                args(ignore).limit(vec![gitlink("sub")]),
                vec![gitlink("sub")],
                "{ignore:?} keeps a changed pointer"
            );
        }
        assert!(
            args(Some(IgnoreSubmodules::All))
                .limit(vec![gitlink("sub")])
                .is_empty(),
            "All drops it"
        );
    }

    /// The filter is scoped to gitlink entries alone - an ordinary file
    /// changed alongside a submodule survives `All` untouched.
    #[test]
    fn all_leaves_non_gitlink_entries_alone() {
        let entries = args(Some(IgnoreSubmodules::All)).limit(vec![regular("f"), gitlink("sub")]);
        assert_eq!(entries, vec![regular("f")]);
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

/// `l s`'s switches - `magit-shortlog`'s `["Arguments"]` group.
///
/// **Two are on when the popup opens**, which is unusual and is magit's
/// doing: the prefix carries `:value '("--numbered" "--summary")`, not a
/// mode default the way the diff popup's `--stat` arrives.
///
/// `-g --group=` has no field yet: its `:choices` are
/// `author|committer|trailer:` and the last is a *prefix* wanting a token
/// rather than a value, which is a different shape from three flags. It
/// stays listed and off - see the row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortlogArgs {
    /// `-n --numbered`. On by default.
    pub numbered: bool,
    /// `-s --summary`. On by default.
    pub summary: bool,
    /// `-e --email`.
    pub email: bool,
    /// `-g --group=`, one of `author`, `committer` or `trailer:`.
    ///
    /// A `String` rather than an enum: `trailer:` is a *prefix* in git's
    /// grammar - the real form is `--group=trailer:<token>` - and magit
    /// offers the bare prefix as one of its three `:choices`. git accepts
    /// it, grouping by a trailer whose name is empty and printing nothing,
    /// so an enum of three would have to model "a prefix with no token"
    /// as a value anyway.
    pub group: Option<String>,
}

impl Default for ShortlogArgs {
    fn default() -> Self {
        ShortlogArgs {
            numbered: true,
            summary: true,
            email: false,
            group: None,
        }
    }
}

impl ShortlogArgs {
    /// The flags in git's own long spelling, in magit's row order.
    pub fn argv(&self) -> Vec<String> {
        [
            self.numbered.then(|| "--numbered".to_string()),
            self.summary.then(|| "--summary".to_string()),
            self.email.then(|| "--email".to_string()),
            self.group.as_ref().map(|g| format!("--group={g}")),
        ]
        .into_iter()
        .flatten()
        .collect()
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
    ///
    /// **[`None`] is an unlimited log** - the `-n` argument absent
    /// altogether, which is the state `=`
    /// ([`LimitChange::Toggle`](crate::log::LimitChange)) toggles into and
    /// what an unset `-n` in the `l` popup means. It is not a rare
    /// corner: two of magit's own rules are phrased against it, dropping
    /// `--color` and `--show-signature` when `-n` "isn't set" as
    /// distinct from when it is merely large.
    pub limit: Option<usize>,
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
    /// `-p --patch` and `-s --stat`, which append the commit's diff or
    /// its diffstat to git's output.
    ///
    /// **With `--graph` on they are body text, not sections.**
    /// `magit-log-wash-rev`'s washing branch is guarded by
    /// `(looking-at "^\\(---\\|\n\\s\\|\ndiff\\)")`, and graph columns
    /// push those lines off the line start so `^diff` never matches - so
    /// the graph case falls to the loop that walks them as body. Turn the
    /// graph off and the same branch fires `magit-diff-wash-diffs` and the
    /// commit grows children, which is a different piece of work (#88).
    pub patch: bool,
    pub stat: bool,
    /// `=S --show-signature`, which magit **never passes to git**: it
    /// removes the argument and puts `%G?` in the `--format` instead, so
    /// git does the gpg work and reports one character.
    ///
    /// Dropped without `-n` or past `magit-log-show-signatures-limit`
    /// (256), "checking the signature of a large number of commits [being]
    /// just too slow" - structurally the same rule as `color`'s below.
    pub show_signature: bool,
    /// `-c --color`, which makes **git** wrap each graph lane in an SGR
    /// pair; magit turns those into faces with `ansi-color`, and wagit
    /// parses them into [`GraphArt`]'s colours.
    ///
    /// **Not passed unconditionally.** `magit-log--maybe-drop-color-graph`
    /// removes it unless `--graph` is on *and* `-n` is set *and* the count
    /// is at most `magit-log-color-graph-limit` (256) - `ansi-color` being
    /// "just too slow" past that. magit's own default `-n256` survives by
    /// one, `(> limit 256)` being false at exactly 256.
    pub color: bool,
    /// `-h`, magit's `++header` - and it is **magit's own argument, not
    /// git's**, which is what the `++` prefix marks. Magit consumes it and
    /// appends `magit-log-revision-headers-format` to the log's
    /// `--format`, so each entry gains its body, its notes, and `Author:`
    /// and `Committer:` lines under the summary.
    ///
    /// A rendering change and nothing more: checked against a real magit
    /// log buffer, a commit with this on still reports `children: 0` and
    /// no content, and `magit-section-toggle` on it does nothing. The
    /// leaf-ness of a log commit survives, which is the invariant this
    /// row could plausibly have broken.
    pub header: bool,
    pub order: Option<LogOrder>,
    /// `--author=`.
    pub author: Option<String>,
    /// `--grep=`.
    pub grep: Option<String>,
    /// `-G`: commits whose diff contains a match for this regex.
    pub search_changes: Option<String>,
    /// `-S`: commits that change the number of occurrences of this string.
    pub search_occurrences: Option<String>,
    /// `-L<start>,<end>:<file>` or `-L:<funcname>:<file>` (#78), held as
    /// the whole argument after `-L` because that is what magit's own
    /// reader produces: `magit-read-file-trace` reads a file and a trace
    /// string separately and returns `(concat trace ":" file)`, a single
    /// `transient-option` value.
    ///
    /// **It changes what a log *is*, not how one is drawn.** The entries
    /// stop being "commits reachable from REVS" and become "commits
    /// touching this range", and each carries that range's own diff -
    /// which is why it also drops `--graph` (`magit-log-remove-graph-args`
    /// lists it beside `--follow`/`-G`/`-S`) and why it is the log
    /// popup's one switch that needed a read rather than a rendering.
    pub line_trace: Option<String>,
    /// `--follow`, which git accepts only alongside a single path.
    pub follow: bool,
    /// Paths after `--`.
    pub paths: Vec<String>,
    /// What the walk starts from - magit's `magit-buffer-revisions`, which
    /// it keeps beside the arguments rather than among them. Held here
    /// because this type already carries magit's FILES (`paths`), and
    /// splitting one of the pair out would leave the log's identity in two
    /// places.
    ///
    /// Not always a revision: the four "log over other refs" rows pass
    /// `--branches`, `--remotes` and `--all`, which are selectors git
    /// takes in the same position. Magit passes them as REVS too.
    ///
    /// **Empty means git's own default, `HEAD`** - which is what `l` has
    /// always passed, and what keeps an unborn or detached head working
    /// where naming the branch would not.
    pub revs: Vec<String>,
}

impl Default for LogArgs {
    fn default() -> Self {
        LogArgs {
            limit: Some(256),
            graph: true,
            decorate: true,
            reverse: false,
            simplify_by_decoration: false,
            show_signature: false,
            patch: false,
            stat: false,
            color: false,
            header: false,
            order: None,
            author: None,
            grep: None,
            search_changes: None,
            search_occurrences: None,
            line_trace: None,
            follow: false,
            paths: Vec::new(),
            revs: Vec::new(),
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
    Commit {
        commit: Commit,
        graph: GraphArt,
        /// This commit's file-level diff, structured into real
        /// `FileEntry`/`Hunk`s - populated only when the log was read
        /// with `--graph` off and `-p`/`--patch` on (#88), which is the
        /// one configuration where a real Magit log commit grows
        /// children and becomes foldable rather than staying a leaf. See
        /// `wagit-git`'s `log_diff` module. Empty everywhere else,
        /// including every `--graph`-on read (#87's flat body-line
        /// rendering handles that case instead, via `LogEntry::Header`).
        diff: Vec<FileEntry>,
        /// This commit's diffstat - `(path, added, removed)` per file -
        /// populated whenever the log was read with `--graph` off and
        /// `-s`/`--stat` on (#89), independent of whether `-p` is also on:
        /// a real Magit log commit grows a `(diffstat)` section in either
        /// case, sibling to `-p`'s own file sections and drawn first. See
        /// `wagit-git`'s `log_diff` module. Empty everywhere else,
        /// including every `--graph`-on read (unchanged from #87/#88: a
        /// diffstat there stays flat body text via `LogEntry::Header`).
        diffstat: Vec<(String, usize, usize)>,
    },
    /// A graph-only line, carrying no commit. Renders, but is not a
    /// section: magit emits these inside the preceding commit's section
    /// without a heading of their own, so `n`/`p` steps over them.
    Graph(GraphArt),
    /// One line of the block `++header` adds under a commit - a body line,
    /// a note line, `Author:`/`Committer:`, or one of the blank lines
    /// separating them.
    ///
    /// Same non-section semantics as [`LogEntry::Graph`], and for the same
    /// reason: magit draws these inside the preceding commit's *heading*
    /// region rather than as a child section, so the commit stays a leaf
    /// and `n`/`p` steps over them.
    ///
    /// One entry per line rather than one block per commit, because that
    /// is how they arrive - git prefixes every one with the graph columns,
    /// so the graph is per line and cannot be hoisted.
    Header { graph: GraphArt, text: String },
}

/// git's `%G?` verdict on a commit's signature - **git's answer, not
/// magit's**: magit puts the specifier in its `--format` and reads back
/// one character rather than running gpg itself.
///
/// Every letter git documents. [`SignatureStatus::from_char`] answers
/// `None` for anything else, and the *parser* turns that into
/// `Signature::None` rather than a failure - `magit-log-wash-rev` sends
/// `?N` and `_` to the same face, and dropping the row would lose a
/// commit from the log over a letter git might add later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureStatus {
    Good,
    Bad,
    Untrusted,
    Expired,
    ExpiredKey,
    Revoked,
    Error,
    /// `N` - no signature at all, which is most commits.
    None,
}

impl SignatureStatus {
    pub fn from_char(c: char) -> Option<SignatureStatus> {
        Some(match c {
            'G' => SignatureStatus::Good,
            'B' => SignatureStatus::Bad,
            'U' => SignatureStatus::Untrusted,
            'X' => SignatureStatus::Expired,
            'Y' => SignatureStatus::ExpiredKey,
            'R' => SignatureStatus::Revoked,
            'E' => SignatureStatus::Error,
            'N' => SignatureStatus::None,
            _ => return None,
        })
    }
}

/// One `refs/stash` reflog entry, as magit reads it:
/// `%gd%x00%aN%x00%at%x00%gs`. `index` is the `N` of the `stash@{N}`
/// selector `%gd` carries, which is also the row's position in the list.
///
/// `message` keeps the `On <branch>: ` prefix git writes. A *reflog* row
/// would have that prefix split off into an action column, but
/// `magit-log-wash-rev` gates both extra columns on `(eq style 'reflog)`
/// and a stash is washed with the `stash` style, so nothing here is
/// separated out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    pub index: u32,
    pub message: String,
    /// `%aN`, which no buffer draws: `magit-stashes-margin` is
    /// `magit-log-margin` with AUTHOR replaced by nil, and the status
    /// buffer's stash rows carry no margin at all. Read because magit
    /// reads it, and the same unused-author shape a reflog row has.
    pub author: String,
    /// `%at` in seconds, which the stashes buffer's margin ages.
    pub date: i64,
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
    /// The closest tag reachable from `HEAD`, with how far past it `HEAD`
    /// sits - `magit-get-current-tag` with its WITH-DISTANCE argument.
    pub tag: Option<TagDistance>,
    /// The closest tag `HEAD` is reachable *from*, with how many commits
    /// it holds that `HEAD` does not - `magit-get-next-tag`.
    ///
    /// Separate from [`Branch::tag`] because magit reports both at once
    /// and changes the label when it does: `Tags: v1 (1), v2 (1)` rather
    /// than `Tag: v1 (1)`.
    pub next_tag: Option<TagDistance>,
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
    /// This ref's tip's *committer* name and date - `magit-refs--maybe-
    /// format-margin`'s own `%cN%x00%ct`, **committer, not author** (the
    /// one field the log buffer's own margin reads the other of). `None`
    /// when the refs margin is not active: `(when (magit--right-margin-
    /// active) ...)` gates the read in magit too, so the cost - one commit
    /// lookup per ref - is paid only once `L L` turns the margin on
    /// (#167).
    pub margin: Option<(String, i64)>,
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
    /// See [`LocalRef::margin`].
    pub margin: Option<(String, i64)>,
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
    /// See [`LocalRef::margin`].
    pub margin: Option<(String, i64)>,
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
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CloneKind {
    #[default]
    Regular,
    /// `s`, which magit gives `--depth=1` unless a prefix argument asks
    /// for another depth.
    ///
    /// **The depth is not the prefix argument's value**, which this doc
    /// asserted until 2026-09-14 and #112 had already corrected: magit is
    /// `(if current-prefix-arg (read-number "Depth: " 1) 1)`
    /// (magit-clone.el:185), so the prefix is a *gate* on a separate read
    /// and a boolean flag is sufficient. wagit takes the default depth
    /// for a different reason, recorded at #155: magit performs that read
    /// inside one command invocation, where `current-prefix-arg` stays
    /// live for the whole interactive spec, while wagit's step sequence
    /// spans several keypresses and the flag is spent by the first. What
    /// is missing is a prefix that survives an open step sequence, not an
    /// accumulator - which `Transient::steps_prefix` now is, so the depth
    /// really is read and rides here.
    ///
    /// `1` is magit's own default, the else-branch of that `if`.
    ///
    /// **Text rather than a number**, and deliberately: magit's
    /// `read-number` re-prompts until the answer parses, which wagit's
    /// value reads do not do - they pass the text through and let git
    /// complain, #20's recorded call for `-m --mainline=`. Parsing here
    /// and falling back to 1 would be the worst of both, since `abc`
    /// would clone depth 1 and report success - a silent wrong result
    /// where git would have refused.
    Shallow {
        depth: String,
    },
    Bare,
    Mirror,
}

impl CloneKind {
    /// Whether the clone ends up with a worktree. Magit shows a status
    /// buffer either way; wagit cannot, `Repository::open` refusing a bare
    /// repository outright.
    pub fn has_worktree(self) -> bool {
        matches!(self, CloneKind::Regular | CloneKind::Shallow { .. })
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

/// One row of the modules-list buffer (`o l`, `magit-list-submodules`) -
/// richer than [`Submodule`], and deliberately a separate read rather than
/// extending that type: every other row in the submodule popup only ever
/// needs `path`/`populated`, and computing `branch`/`version` for them
/// would be two wasted `git -C <module>` calls per module on every popup
/// interaction that lists candidates. Unpopulated modules never reach this
/// list at all - `magit-submodule-list-refresh`'s own filter.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubmoduleListEntry {
    pub path: String,
    /// `git symbolic-ref --short HEAD` inside the module - `None` on a
    /// detached HEAD, magit's own `magit-get-current-branch` returning nil
    /// there.
    pub branch: Option<String>,
    /// `git describe --tags --dirty`, falling back to the committer-date
    /// MELPA form when the module has no tags - `magit-repolist-column-
    /// version`. A leading space is prepended when the value starts with
    /// a digit, which is real magit's own rule and a literal character in
    /// the string, not merely a face-positioning artifact (confirmed
    /// against a live dump). The face logic magit layers on top (bold
    /// distance, red dirty suffix, and the "Resume development" -> `+`
    /// substitution for Emacs-package-style versioning) is presentation
    /// this buffer doesn't reproduce - wagit's rows are plain text, like
    /// `Path`'s own column - and the "Resume development" case rewrites
    /// the string itself rather than just its face, but is an Emacs-
    /// package-authoring convention with no relevance to an arbitrary git
    /// repository, so it's declined rather than ported.
    pub version: Option<String>,
    /// `B<P`/`B<U`/`B>P`/`B>U`: `git rev-list --left-right --count
    /// HEAD...<target>` against the module's own push-branch and
    /// upstream, in each direction - `magit-repolist-column-unpulled/
    /// unpushed-from/to-{pushremote,upstream}`. `None`, not `Some(0)`,
    /// when the reference side doesn't resolve for this module (no
    /// upstream configured, or no `pushRemote`/`pushDefault`) - magit's
    /// own `and$` short-circuit, and a real rule confirmed against a live
    /// dump: a module with an auto-set upstream but no push-remote reads
    /// `0`/`0` on the upstream pair and blank on the push-remote pair.
    pub unpulled_from_push_remote: Option<u32>,
    pub unpulled_from_upstream: Option<u32>,
    pub unpushed_to_push_remote: Option<u32>,
    pub unpushed_to_upstream: Option<u32>,
    /// `S`/`B`: stash count and local-branch count -
    /// `magit-repolist-column-stashes`/`-branches`. Unconditional, unlike
    /// the four fields above: zero is a real, valid count here, never
    /// blank.
    pub stash_count: u32,
    pub branch_count: u32,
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
    Range {
        from: String,
        to: String,
    },
    Commit(String),
    Unstaged,
    Staged,
    /// `git diff <rev>` - the working tree against a revision, `None`
    /// meaning `HEAD`. The revision is carried because `d r` given a bare
    /// one produces this buffer, and `W s` re-runs the buffer's own query:
    /// writing `git diff HEAD` there would save a patch of something the
    /// buffer is not showing.
    Worktree(Option<String>),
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

// `NotesArgs` was here, bundling `--ref=`, `--strategy=` and `--dry-run`
// into one value every `T` row received. No magit notes command reads more
// than one of the three, so the bundle only ever let a row send arguments
// git rejects; `NotesOps` names them per method instead, and the struct is
// deleted rather than left for the next caller to misuse.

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

#[cfg(test)]
mod hunk_header_tests {
    use super::{DiffLine, Hunk};

    fn hunk(old_start: u32, old_count: u32, new_start: u32, new_count: u32) -> Hunk {
        Hunk {
            old_start,
            old_count,
            new_start,
            new_count,
            lines: Vec::<DiffLine>::new(),
        }
    }

    /// `xdl_emit_hunk_hdr`'s three rules, each against a header a real
    /// `git diff -U0` printed: the count is omitted at 1, and a **zero**
    /// count moves its start back one - the number then names the line the
    /// gap sits after, there being none inside it to name.
    ///
    /// The zero rule was missing until 2026-08-31 and wrong on every
    /// zero-count hunk wagit drew, which at `-U0` is most of them. It
    /// reaches `git apply` as well as the screen: `hunk_patch_block`
    /// builds a patch from this same string.
    #[test]
    fn a_hunk_header_is_spelled_the_way_git_spells_it() {
        assert_eq!(hunk(5, 1, 5, 1).header(), "@@ -5 +5 @@");
        assert_eq!(hunk(1, 6, 1, 7).header(), "@@ -1,6 +1,7 @@");
        // A pure deletion: `git diff -U0` prints `@@ -2 +1,0 @@`.
        assert_eq!(hunk(2, 1, 2, 0).header(), "@@ -2 +1,0 @@");
        // A pure insertion: `@@ -2,0 +3 @@`.
        assert_eq!(hunk(3, 0, 3, 1).header(), "@@ -2,0 +3 @@");
    }

    /// A zero count at line 1 has nothing to move back to, and git prints
    /// `0` there rather than underflowing.
    #[test]
    fn a_zero_count_at_the_start_of_a_file_reads_zero() {
        assert_eq!(hunk(1, 0, 1, 1).header(), "@@ -0,0 +1 @@");
    }
}
