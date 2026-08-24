use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{StashOps, StashOptions};
use wagit_domain::types::{DiffArgs, Stash, StashDiff};

impl StashOps for Repository {
    fn list_stashes(&self) -> Result<Vec<Stash>, GitError> {
        crate::stash::list_stashes(self)
    }
    fn stash_diff(&self, index: u32, args: &DiffArgs) -> Result<StashDiff, GitError> {
        crate::stash::stash_diff(self, index, args)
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
    fn stash_branch(&self, index: u32, name: &str) -> Result<(), GitError> {
        crate::commands::stash_branch(self.workdir(), index, name)
    }
    fn stash_patch_filename(&self, index: u32) -> Result<String, GitError> {
        crate::commands::stash_patch_filename(self.workdir(), index)
    }
}
