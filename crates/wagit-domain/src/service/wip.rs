/// `refs/wip/` - magit's work-in-progress refs, which `z r` writes.
///
/// Its own port for the same reason `.git/sequencer` and
/// `.git/rebase-merge` have theirs: this is a distinct piece of repository
/// state with its own namespace, not a variation on stashing.
///
/// Everything here is plumbing (`write-tree`, `commit-tree`, `read-tree`),
/// which is why the names say what git command answers them rather than
/// naming a porcelain concept that does not exist.
pub trait WipOps {
    /// `magit-wip-get-ref` - `git symbolic-ref HEAD`, or the literal
    /// `HEAD` on a detached one, and `None` unless it resolves. Magit's
    /// `when-let` makes an unborn HEAD a silent no-op rather than an
    /// error, which is what the `None` carries here.
    fn wip_head_ref(&self) -> Option<String>;
    /// `git write-tree` - the index as a tree, which is the index side's
    /// whole content.
    fn index_tree(&self) -> Result<String, crate::GitError>;
    /// The worktree as a tree, through magit's temp-index dance:
    /// `read-tree --reset -i <parent> --index-output=<tmp>`, then
    /// `add -u .` and `write-tree` against that index. The real index is
    /// never touched, which is the whole point - a wip commit must not
    /// disturb what is staged.
    fn worktree_tree(&self, parent: &str) -> Result<String, crate::GitError>;
    /// `git commit-tree --no-gpg-sign -p <parent>... -m <message> <tree>`.
    fn commit_tree(
        &self,
        message: &str,
        tree: &str,
        parents: &[&str],
    ) -> Result<String, crate::GitError>;
    /// `git update-ref --create-reflog -m <message> <ref> <rev>`.
    ///
    /// Separate from [`super::RefsOps::update_ref`] over `--create-reflog`,
    /// which is not incidental: a wip ref's *reflog* is the history, since
    /// the ref itself only ever names the latest snapshot.
    fn update_wip_ref(
        &self,
        refname: &str,
        rev: &str,
        message: &str,
    ) -> Result<(), crate::GitError>;
    /// Whether two trees differ - `git diff-tree --quiet <a> <b> --`
    /// *failing*, which is magit's own test (`magit-git-failure`).
    fn trees_differ(&self, a: &str, b: &str) -> bool;
}
