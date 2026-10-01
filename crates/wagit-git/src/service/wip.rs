use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{RefsOps, WipOps};

impl WipOps for Repository {
    /// `magit-wip-get-ref`. A detached HEAD has no symbolic ref, and magit
    /// falls back to the literal `HEAD` there; an unborn one has neither,
    /// which is the `None` its `when-let` turns into a silent no-op.
    fn wip_head_ref(&self) -> Option<String> {
        let head = crate::commands::symbolic_ref_head(self.workdir())
            .unwrap_or_else(|| "HEAD".to_string());
        self.rev_verify(&head).then_some(head)
    }
    fn index_tree(&self) -> Result<String, GitError> {
        crate::commands::write_tree_in(self.workdir(), &[])
    }
    fn worktree_tree(&self, parent: &str) -> Result<String, GitError> {
        crate::commands::worktree_tree(self.workdir(), self.gix().path(), parent)
    }
    fn commit_tree(&self, message: &str, tree: &str, parents: &[&str]) -> Result<String, GitError> {
        crate::commands::commit_tree(self.workdir(), message, tree, parents, &[])
    }
    fn update_wip_ref(&self, refname: &str, rev: &str, message: &str) -> Result<(), GitError> {
        crate::commands::update_wip_ref(self.workdir(), refname, rev, message)
    }
    fn trees_differ(&self, a: &str, b: &str) -> bool {
        crate::commands::trees_differ(self.workdir(), a, b)
    }
}
