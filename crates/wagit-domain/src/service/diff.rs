use crate::types::{CommitDetail, DiffArgs, FileEntry};

/// The six reads behind every diff/revision buffer.
pub trait DiffOps {
    fn commit_diff(&self, sha: &str, args: &DiffArgs) -> Result<Vec<FileEntry>, crate::GitError>;
    /// `d r`: what changed between two revisions, in that direction -
    /// `git diff <from> <to>`.
    fn diff_range(
        &self,
        from: &str,
        to: &str,
        args: &DiffArgs,
    ) -> Result<Vec<FileEntry>, crate::GitError>;
    /// `d w`: a revision against the working tree - staged and unstaged
    /// change in one diff, which is what distinguishes it from the status
    /// buffer's two separate sections. Untracked files are not in it, as
    /// they are not in `git diff <rev>`.
    ///
    /// **`rev` is the base and `None` means `HEAD`**, which is magit's own
    /// shape: `magit-diff-working-tree` is `(magit-diff-setup-buffer (or
    /// rev "HEAD") ...)` (magit-diff.el:1456). `d r` given a bare revision
    /// is the same read with the revision named, reaching that call
    /// through `magit-diff-range` - so the two rows share this rather than
    /// a bare revision becoming a tree-to-tree diff, which would leave
    /// uncommitted work out of a diff magit puts it in.
    ///
    /// There is deliberately no separate HEAD-only method: two functions
    /// documented as the same read is how a later caller picks the wrong
    /// one with no compile error.
    fn diff_worktree(
        &self,
        rev: Option<&str>,
        args: &DiffArgs,
    ) -> Result<Vec<FileEntry>, crate::GitError>;
    /// `d p`, `magit-diff-paths`: two arbitrary files on disk, which is
    /// `git diff --no-index -- <a> <b>`.
    ///
    /// **Takes no [`DiffArgs`], and that is magit's own call rather than a
    /// simplification.** `magit-diff-paths` passes `--no-index` as the
    /// *typearg* and `nil` as `args`:
    ///
    /// ```elisp
    /// (magit-diff-setup-buffer nil "--no-index" nil
    ///                          (list (magit-convert-filename-for-git (expand-file-name a))
    ///                                (magit-convert-filename-for-git (expand-file-name b)))
    ///                          'undefined)
    /// ```
    ///
    /// so none of the `d` popup's switches reach this buffer - not even
    /// `--stat`, which every other diff buffer opens with.
    ///
    /// Neither path need be in any repository, so this is the one diff
    /// read that is not a tree diff at all.
    fn diff_no_index(&self, a: &str, b: &str) -> Result<Vec<FileEntry>, crate::GitError>;
    /// `RET` on the "Unstaged changes" header - magit's
    /// `magit-diff-unstaged`: the working tree against the index. A *live*
    /// read, unlike the `d u` popup row, which is served from the snapshot
    /// already on screen; magit re-runs `git diff` here and the two can
    /// legitimately disagree after a change on disk.
    fn diff_unstaged(&self, args: &DiffArgs) -> Result<Vec<FileEntry>, crate::GitError>;
    /// `RET` on the "Staged changes" header - magit's `magit-diff-staged`:
    /// the index against HEAD. A live read, for the same reason.
    fn diff_staged(&self, args: &DiffArgs) -> Result<Vec<FileEntry>, crate::GitError>;
    /// Everything magit's revision buffer shows - see [`crate::types::CommitDetail`].
    /// Separate from `commit_diff` because it costs several extra reads
    /// (branch containment, the nearest tags) that a log listing must not
    /// pay per row.
    fn commit_detail(&self, sha: &str, args: &DiffArgs) -> Result<CommitDetail, crate::GitError>;
}
