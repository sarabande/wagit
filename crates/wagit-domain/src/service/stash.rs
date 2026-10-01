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

/// Which untracked files a stash takes in - magit's UNTRACKED argument,
/// whose three values are `nil`, `t` (`-u`) and `'all` (`-a`).
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Untracked {
    #[default]
    None,
    Tracked,
    All,
}

impl Untracked {
    /// Whether ignored files count too - `'all`, and the `-x` that goes
    /// with it when the worktree is cleaned afterwards.
    pub fn ignored(self) -> bool {
        self == Untracked::All
    }

    pub fn any(self) -> bool {
        self != Untracked::None
    }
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
    /// `magit-stash-create`: build the commit a stash points at, without
    /// storing it anywhere. Plumbing rather than `git stash`, because
    /// that is what lets *one side* of the change be stashed on its own -
    /// see the infra implementation for the temp-index dance.
    ///
    /// Returns the new commit.
    fn stash_create(
        &self,
        message: &str,
        index: bool,
        worktree: bool,
        untracked: Untracked,
    ) -> Result<String, crate::GitError>;
    /// `magit-stash-store`: point `refs/stash` at that commit, with a
    /// reflog entry - the stash *list* is that reflog, so a store without
    /// one would be invisible.
    fn stash_store(&self, message: &str, rev: &str) -> Result<(), crate::GitError>;
    /// `magit-stash-summary`: `<branch>: <abbreviated sha> <subject>`.
    ///
    /// The stash messages are built from it rather than from git's own
    /// defaults, and the two columns build different ones - `On <summary>`
    /// for a stash, `WIP on <summary>` for a snapshot - which is why this
    /// hands back the shared half rather than a finished message.
    fn stash_summary(&self) -> Result<String, crate::GitError>;
    /// `git checkout -- .`: the worktree back to the index, index
    /// untouched. Magit's cleanup after stashing the worktree half.
    fn checkout_worktree_from_index(&self) -> Result<(), crate::GitError>;
    /// `git clean --force -d [-x]`, which goes with that checkout when
    /// untracked files were stashed too.
    fn clean_untracked(&self, ignored: bool) -> Result<(), crate::GitError>;
    /// The staged diff applied in reverse to *both* the index and the
    /// worktree - magit's cleanup after stashing the index half, and the
    /// reason `magit-stash-index` says "the stashed changes are applied
    /// in reverse to both".
    fn discard_staged_changes(&self) -> Result<(), crate::GitError>;
    /// `git stash branch`: a new branch at the commit the stash was made
    /// on, with the stash applied and dropped if it applies cleanly.
    fn stash_branch(&self, index: u32, name: &str) -> Result<(), crate::GitError>;
    /// `f` in the stash popup - the filename `magit-stash-format-patch`
    /// computes for a stash's own patch: `git format-patch`'s own
    /// numbering plus git's sanitized-subject specifier, `%f`.
    fn stash_patch_filename(&self, index: u32) -> Result<String, crate::GitError>;
}
