use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::WorktreeOps;
use wagit_domain::types::Worktree;

impl WorktreeOps for Repository {
    fn list_worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        crate::worktree::list_worktrees(self)
    }
    fn worktree_is_dirty(&self, path: &str) -> Result<bool, GitError> {
        crate::worktree::worktree_is_dirty(std::path::Path::new(path))
    }
    fn worktree_add(&self, dir: &str, commit: &str) -> Result<(), GitError> {
        crate::worktree::add(self.workdir(), dir, commit)
    }
    fn worktree_add_branch(&self, dir: &str, branch: &str, start: &str) -> Result<(), GitError> {
        crate::worktree::add_branch(self.workdir(), dir, branch, start)
    }
    fn worktree_move(&self, from: &str, to: &str) -> Result<(), GitError> {
        crate::worktree::move_worktree(self.workdir(), from, to)
    }
    fn worktree_remove(&self, path: &str) -> Result<(), GitError> {
        crate::worktree::remove(self.workdir(), path)
    }
    fn worktree_prune(&self) -> Result<(), GitError> {
        crate::worktree::prune(self.workdir())
    }
}
