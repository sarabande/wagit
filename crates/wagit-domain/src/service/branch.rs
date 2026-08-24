/// Branch and checkout operations.
pub trait BranchOps {
    fn checkout(&self, target: &str) -> Result<(), crate::GitError>;
    /// `X f` - `git checkout <rev> -- <file>`, `magit-file-checkout`.
    fn checkout_file(&self, rev: &str, file: &str) -> Result<(), crate::GitError>;
    /// `X f`'s second step - the paths that exist in a revision, magit's
    /// `magit-revision-files`. Files only; a directory-target candidate
    /// (real Magit offers both) is a documented, narrow divergence.
    fn revision_files(&self, rev: &str) -> Result<Vec<String>, crate::GitError>;
    fn create_branch_and_checkout(
        &self,
        name: &str,
        start_point: Option<&str>,
    ) -> Result<(), crate::GitError>;
    fn list_branches_by_recency(&self) -> Result<Vec<String>, crate::GitError>;
    /// Local branches only, most recently updated first - magit's
    /// `magit-list-local-branch-names`, which never includes a
    /// remote-tracking branch. What `magit-read-local-branch` reads from.
    fn list_local_branches(&self) -> Result<Vec<String>, crate::GitError>;
    /// `git branch -d`: git itself refuses a branch whose commits aren't
    /// merged, which is a better guard than a yes/no prompt - it declines
    /// exactly the deletions that would lose work, and nothing else.
    fn delete_branch(&self, name: &str) -> Result<(), crate::GitError>;
    fn rename_branch(&self, from: &str, to: &str) -> Result<(), crate::GitError>;
    /// Move `branch` to point at `to`, without touching the index or
    /// worktree - the half of `magit-branch-reset` that applies to a branch
    /// you are not standing on.
    fn set_branch_ref(&self, branch: &str, to: &str) -> Result<(), crate::GitError>;
    /// `u` in the branch popup's Configure column - `magit-set-upstream-branch`.
    /// `Some(upstream)` runs `git branch --set-upstream-to`, `None` runs
    /// `git branch --unset-upstream`; not expressible via `config_set`,
    /// since git's own command resolves whether `upstream` is local or
    /// remote-tracking and writes `branch.<name>.remote`/`.merge`
    /// accordingly, logic wagit does not reproduce itself.
    fn set_upstream(&self, branch: &str, upstream: Option<&str>) -> Result<(), crate::GitError>;
    /// The checked-out branch, or `None` on a detached `HEAD` - magit's
    /// `magit-get-current-branch`. `App` already carries this in its
    /// snapshot for most uses; this exists for the rows that need it
    /// *before* the branch popup can supply it as `Ctx`, the same reason
    /// `current_remote` exists beside `Ctx = Option<String>` in the remote
    /// popup's own `C` row.
    fn current_branch(&self) -> Option<String>;
}
