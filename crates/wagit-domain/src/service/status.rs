use crate::types::{Branch, Commit, FileEntry, LogArgs, LogEntry};

/// Status and log reads - what the status buffer's own sections and the log
/// buffer's own listing are built from.
pub trait StatusOps {
    /// `(branch, untracked, unstaged, staged)`. A conflicted path appears
    /// in both `unstaged` and `staged`, as magit shows it.
    fn status(
        &self,
    ) -> Result<(Branch, Vec<FileEntry>, Vec<FileEntry>, Vec<FileEntry>), crate::GitError>;
    fn recent_commits(&self, limit: usize) -> Result<Vec<Commit>, crate::GitError>;
    /// The log buffer's own read: one entry per *line* of `git log
    /// --graph`, so the lanes and the commit-less fork/join lines come
    /// back together with the commits.
    ///
    /// Separate from `recent_commits` because only `magit-log-mode` passes
    /// `--graph`; the four status commit sections do not, and take a
    /// different ordering as a result (`--graph` implies `--topo-order`).
    fn log_entries(&self, args: &LogArgs) -> Result<Vec<LogEntry>, crate::GitError>;
    fn unpushed_commits(&self) -> Result<Vec<Commit>, crate::GitError>;
    /// Magit's `Unpulled from <upstream>` (`..@{upstream}`) - what the
    /// upstream has that HEAD does not.
    fn unpulled_commits(&self) -> Result<Vec<Commit>, crate::GitError>;
    /// Magit's `Unpushed to <push-remote>` (`@{push}..`). Separate from
    /// `unpushed_commits` because a triangular workflow pushes somewhere
    /// other than it pulls, and the two answers differ.
    fn unpushed_to_push_remote(&self) -> Result<Vec<Commit>, crate::GitError>;
    /// Magit's `Unpulled from <push-remote>` (`..@{push}`).
    fn unpulled_from_push_remote(&self) -> Result<Vec<Commit>, crate::GitError>;
}
