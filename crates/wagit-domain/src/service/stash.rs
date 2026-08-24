use crate::types::{DiffArgs, Stash, StashDiff};

/// What to stash - a domain-shaped intent, like `PushTarget`. Turning it
/// into `git stash push` arguments is infra's job.
#[derive(Default)]
pub struct StashOptions<'a> {
    /// `None` lets git generate its own "WIP on <branch>" message.
    pub message: Option<&'a str>,
    pub include_untracked: bool,
    /// Untracked *and* ignored files. Implies `include_untracked`.
    pub all: bool,
    /// Stash everything, but leave staged content staged.
    pub keep_index: bool,
}

pub trait StashOps {
    fn list_stashes(&self) -> Result<Vec<Stash>, crate::GitError>;
    /// `RET` on a stash row - magit's `magit-stash-show`. Three diffs, one
    /// per parent of the stash's merge commit; see [`crate::types::StashDiff`]. Not
    /// expressible as one `diff_range`, which is why it is its own method.
    fn stash_diff(&self, index: u32, args: &DiffArgs) -> Result<StashDiff, crate::GitError>;
    fn stash_push(&self, options: &StashOptions) -> Result<(), crate::GitError>;
    fn stash_apply(&self, index: u32) -> Result<(), crate::GitError>;
    fn stash_pop(&self, index: u32) -> Result<(), crate::GitError>;
    fn stash_drop(&self, index: u32) -> Result<(), crate::GitError>;
    /// `git stash branch`: a new branch at the commit the stash was made
    /// on, with the stash applied and dropped if it applies cleanly.
    fn stash_branch(&self, index: u32, name: &str) -> Result<(), crate::GitError>;
    /// `f` in the stash popup - the filename `magit-stash-format-patch`
    /// computes for a stash's own patch: `git format-patch`'s own
    /// numbering plus git's sanitized-subject specifier, `%f`.
    fn stash_patch_filename(&self, index: u32) -> Result<String, crate::GitError>;
}
