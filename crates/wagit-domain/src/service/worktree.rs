use crate::types::Worktree;

pub trait WorktreeOps {
    /// `git worktree list --porcelain`, main worktree first. A probe rather
    /// than an action, so it stays out of the `$` buffer via
    /// `READ_ONLY_FORMS` - magit draws the same line, feeding its process
    /// buffer from `magit-call-process` and never from a `magit-git-string`
    /// probe.
    fn list_worktrees(&self) -> Result<Vec<Worktree>, crate::GitError>;
    /// Whether the worktree at `path` has anything uncommitted - modified
    /// *or* untracked, as magit's `k` checks before confirming. Asks the
    /// worktree at that path, not this one.
    fn worktree_is_dirty(&self, path: &str) -> Result<bool, crate::GitError>;
    /// `Z b` - `git worktree add <dir> <commit>`.
    fn worktree_add(&self, dir: &str, commit: &str) -> Result<(), crate::GitError>;
    /// `Z c` - `git worktree add -b <branch> <dir> <start>`.
    fn worktree_add_branch(
        &self,
        dir: &str,
        branch: &str,
        start: &str,
    ) -> Result<(), crate::GitError>;
    /// `Z m`. Refusing the main worktree is the caller's job, as it is
    /// magit's - it errors before reaching git.
    fn worktree_move(&self, from: &str, to: &str) -> Result<(), crate::GitError>;
    /// `Z k` - `remove --force`, already confirmed by the time it runs.
    fn worktree_remove(&self, path: &str) -> Result<(), crate::GitError>;
    /// The separate `prune` magit runs after removing.
    fn worktree_prune(&self) -> Result<(), crate::GitError>;
}
