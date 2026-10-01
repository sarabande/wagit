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
    /// `n` - `magit-branch-create`: `git branch <name> <start-point>`,
    /// which leaves `HEAD` alone. `create_branch_and_checkout` above is
    /// the same command's checkout-too sibling.
    fn create_branch(&self, name: &str, start_point: &str) -> Result<(), crate::GitError>;
    fn list_branches_by_recency(&self) -> Result<Vec<String>, crate::GitError>;
    /// Local branches only, most recently updated first - magit's
    /// `magit-list-local-branch-names`, which never includes a
    /// remote-tracking branch. What `magit-read-local-branch` reads from.
    fn list_local_branches(&self) -> Result<Vec<String>, crate::GitError>;
    /// `git branch --contains <rev>` - magit's
    /// `magit-list-containing-branches`. `magit-cherry-harvest` reads it to
    /// find the branch to take a commit *off*: with one answer it takes it
    /// without asking, with several it asks which.
    fn containing_branches(&self, rev: &str) -> Result<Vec<String>, crate::GitError>;
    /// The branches under `refs/remotes/<remote>/`, named relative to that
    /// remote and most recently updated first - magit's
    /// `magit-list-remote-branch-names REMOTE t`, which the fetch popup's
    /// `o` completes over. A *local* read: these are the tracking refs
    /// this repository already has, not what the remote advertises now
    /// (that is [`super::RemoteOps::remote_refs`], and a network call).
    fn list_remote_branches(&self, remote: &str) -> Result<Vec<String>, crate::GitError>;
    /// `git branch -d`: git itself refuses a branch whose commits aren't
    /// merged, which is a better guard than a yes/no prompt - it declines
    /// exactly the deletions that would lose work, and nothing else.
    /// `force` is `git branch -D` rather than `-d`. The branch popup's
    /// `k` passes false and lets git refuse unmerged work; absorb passes
    /// true, as magit's own `magit--merge-absorb-1` does - there the merge
    /// that just succeeded is the proof the commits are safe.
    /// `k`, and absorb's own last step - one `git branch -d`/`-D` for the
    /// whole set, which is what `magit-branch-delete`'s body runs
    /// (`(magit-run-git "branch" (if force "-D" "-d") branches)`) whether
    /// it was given one branch or a region's worth.
    fn delete_branches(&self, names: &[&str], force: bool) -> Result<(), crate::GitError>;
    fn rename_branch(&self, from: &str, to: &str) -> Result<(), crate::GitError>;
    /// Move `branch` to point at `to`, without touching the index or
    /// worktree - the half of `magit-branch-reset` that applies to a branch
    /// you are not standing on.
    fn set_branch_ref(&self, branch: &str, to: &str) -> Result<(), crate::GitError>;
    /// `d` in the branch popup's Configure column -
    /// `magit-branch.<branch>.description`, which is
    /// `(magit-run-git-with-editor "branch" "--edit-description" branch)`.
    ///
    /// An editor row in the `T T` sense: the description *is* what you
    /// type, so wagit's terminal goes with it. Unlike the notes popup's
    /// `[Configure …]` rows this one carries `:transient nil`, so the
    /// popup closes rather than staying open for a second press.
    fn edit_branch_description(&self, branch: &str) -> Result<(), crate::GitError>;
    /// `u` in the branch popup's Configure column - `magit-set-upstream-branch`.
    /// `Some(upstream)` runs `git branch --set-upstream-to`, `None` runs
    /// `git branch --unset-upstream`; not expressible via `config_set`,
    /// since git's own command resolves whether `upstream` is local or
    /// remote-tracking and writes `branch.<name>.remote`/`.merge`
    /// accordingly, logic wagit does not reproduce itself.
    fn set_upstream(&self, branch: &str, upstream: Option<&str>) -> Result<(), crate::GitError>;
    /// Every local branch with its upstream, as
    /// `git for-each-ref refs/heads
    /// --format='%(refname:short)\t%(upstream:short)'` reports them -
    /// magit reads exactly this to find the branches whose upstream has
    /// to follow a renamed default branch. `None` is a branch with no
    /// upstream configured.
    fn branch_upstreams(&self) -> Result<Vec<(String, Option<String>)>, crate::GitError>;
    /// The checked-out branch, or `None` on a detached `HEAD` - magit's
    /// `magit-get-current-branch`. `App` already carries this in its
    /// snapshot for most uses; this exists for the rows that need it
    /// *before* the branch popup can supply it as `Ctx`, the same reason
    /// `current_remote` exists beside `Ctx = Option<String>` in the remote
    /// popup's own `C` row.
    fn current_branch(&self) -> Option<String>;
}
