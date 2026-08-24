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
    /// `d w`: HEAD against the working tree - staged and unstaged change in
    /// one diff, which is what distinguishes it from the status buffer's
    /// two separate sections. Untracked files are not in it, as they are
    /// not in `git diff HEAD`.
    fn diff_worktree(&self, args: &DiffArgs) -> Result<Vec<FileEntry>, crate::GitError>;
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
