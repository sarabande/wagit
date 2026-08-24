/// Remote CRUD and reads - kept separate from [`super::sync::SyncOps`] on
/// purpose: managing what a remote *is* and running push/fetch/pull against
/// it are different concerns, already split into different popups
/// (`M` vs. `P`/`f`/`F`) in wagit-app.
pub trait RemoteOps {
    /// Configured remote names, for the fetch popup's "elsewhere" picker -
    /// the remote equivalent of `list_branches_by_recency`.
    fn list_remotes(&self) -> Result<Vec<String>, crate::GitError>;
    /// Every ref a remote advertises - `git ls-remote`, which magit's
    /// `magit-read-refspec` completes over. A network call, so it runs
    /// when a picker opens rather than with every refresh.
    fn remote_refs(&self, remote: &str) -> Result<Vec<String>, crate::GitError>;
    /// The current branch's remote - magit's `magit-get-current-remote`,
    /// which is the scope the remote popup gates its Variables group on.
    fn current_remote(&self) -> Option<String>;
    /// `M a` - `git remote add [-f] NAME URL`.
    fn add_remote(&self, name: &str, url: &str, fetch: bool) -> Result<(), crate::GitError>;
    /// `M r` - `git remote rename FROM TO`.
    fn rename_remote(&self, from: &str, to: &str) -> Result<(), crate::GitError>;
    /// `M k` - `git remote remove NAME`.
    fn remove_remote(&self, name: &str) -> Result<(), crate::GitError>;
    /// `M p` - `git remote prune NAME`.
    fn prune_remote(&self, name: &str) -> Result<(), crate::GitError>;
}
