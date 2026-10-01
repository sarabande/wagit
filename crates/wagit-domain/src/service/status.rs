use crate::types::{Commit, LogArgs, LogEntry, ReflogEntry, StatusRead};

/// Status and log reads - what the status buffer's own sections and the log
/// buffer's own listing are built from.
pub trait StatusOps {
    /// `(branch, untracked, unstaged, staged)`. A conflicted path appears
    /// in both `unstaged` and `staged`, as magit shows it.
    fn status(&self) -> Result<StatusRead, crate::GitError>;
    fn recent_commits(&self, limit: usize) -> Result<Vec<Commit>, crate::GitError>;
    /// The log buffer's own read: one entry per *line* of `git log
    /// --graph`, so the lanes and the commit-less fork/join lines come
    /// back together with the commits.
    ///
    /// Separate from `recent_commits` because only `magit-log-mode` passes
    /// `--graph`; the four status commit sections do not, and take a
    /// different ordering as a result (`--graph` implies `--topo-order`).
    ///
    /// `shortstat` is the buffer's own `magit-log-margin-show-shortstat`
    /// (`L x`), not one of `args` - it is margin state rather than a git
    /// argument, and magit keeps it in a separate buffer-local variable
    /// for exactly that reason. It reaches a read at all because magit
    /// resolves its margins while washing the buffer, once; wagit rebuilds
    /// every row every frame, so the per-commit `git show` this needs has
    /// to happen here instead. Off leaves every `Commit::shortstat` at
    /// `None` and costs nothing.
    fn log_entries(
        &self,
        args: &LogArgs,
        shortstat: bool,
    ) -> Result<Vec<LogEntry>, crate::GitError>;
    /// `magit-log-format-shortstat-margin`'s read for revisions already
    /// listed - one entry per input, in order.
    ///
    /// Exists because `magit-toggle-log-margin-style` calls
    /// `magit-set-buffer-margins`, which re-formats the margins of the
    /// sections already washed and **does not re-run the log**. Filling
    /// the numbers by re-reading would make `L x` an implicit `g`: a
    /// commit made in another terminal since the buffer opened would
    /// appear on the keypress, which magit's does not.
    ///
    /// `Ok(None)` at a position is a commit git reported no shortstat
    /// for - see [`crate::types::Commit::shortstat`].
    fn commit_shortstats(
        &self,
        revs: &[String],
    ) -> Result<Vec<Option<crate::types::ShortStat>>, crate::GitError>;
    /// A reflog buffer's own listing - `magit-reflog-mode`'s read, which
    /// is `git reflog show` rather than `git log`, and so carries an
    /// action per row that no log format produces.
    ///
    /// `refname` is what magit calls `magit-buffer-refname`: a branch,
    /// `HEAD`, or any other ref that has a log.
    fn reflog_entries(
        &self,
        refname: &str,
        limit: Option<usize>,
    ) -> Result<Vec<ReflogEntry>, crate::GitError>;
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
