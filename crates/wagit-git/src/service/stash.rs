use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{StashOps, StashOptions};
use wagit_domain::types::{DiffArgs, Stash, StashDiff};

impl StashOps for Repository {
    fn list_stashes(&self) -> Result<Vec<Stash>, GitError> {
        crate::stash::list_stashes(self)
    }
    /// All three of a stash's sections are narrowed, as `git stash show
    /// -p -- <path>` narrows every diff it prints.
    fn stash_diff(&self, index: u32, args: &DiffArgs) -> Result<StashDiff, GitError> {
        let args = &crate::diff::resolved(self, args)?;
        crate::stash::stash_diff(self, index, args).map(|mut diff| {
            diff.unstaged = args.limit(diff.unstaged);
            diff.staged = args.limit(diff.staged);
            diff.untracked = args.limit(diff.untracked);
            diff
        })
    }
    fn stash_push(&self, options: &StashOptions) -> Result<(), GitError> {
        crate::commands::stash_push(self.workdir(), options)
    }
    fn stash_apply(&self, index: u32) -> Result<(), GitError> {
        crate::commands::stash_apply(self.workdir(), index)
    }
    fn stash_pop(&self, index: u32) -> Result<(), GitError> {
        crate::commands::stash_pop(self.workdir(), index)
    }
    fn stash_drop(&self, index: u32) -> Result<(), GitError> {
        crate::commands::stash_drop(self.workdir(), index)
    }
    fn stash_create(
        &self,
        message: &str,
        index: bool,
        worktree: bool,
        untracked: wagit_domain::service::Untracked,
    ) -> Result<String, GitError> {
        crate::commands::stash_create(
            self.workdir(),
            self.gix().git_dir(),
            message,
            index,
            worktree,
            match untracked {
                wagit_domain::service::Untracked::None => crate::commands::Untracked::None,
                wagit_domain::service::Untracked::Tracked => crate::commands::Untracked::Tracked,
                wagit_domain::service::Untracked::All => crate::commands::Untracked::All,
            },
        )
    }
    fn stash_store(&self, message: &str, rev: &str) -> Result<(), GitError> {
        crate::commands::stash_store(self.workdir(), message, rev)
    }
    fn stash_summary(&self) -> Result<String, GitError> {
        crate::commands::stash_summary(self.workdir())
    }
    fn checkout_worktree_from_index(&self) -> Result<(), GitError> {
        crate::commands::checkout_index_into_worktree(self.workdir())
    }
    fn clean_untracked(&self, ignored: bool) -> Result<(), GitError> {
        crate::commands::clean_untracked(self.workdir(), ignored)
    }
    fn discard_staged_changes(&self) -> Result<(), GitError> {
        crate::commands::discard_staged_changes(self.workdir())
    }
    fn stash_branch(&self, index: u32, name: &str) -> Result<(), GitError> {
        crate::commands::stash_branch(self.workdir(), index, name)
    }
    fn stash_patch_filename(&self, index: u32) -> Result<String, GitError> {
        crate::commands::stash_patch_filename(self.workdir(), index)
    }
}
