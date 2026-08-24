//! The 3 stash-transient actions - unlike commit/push, these call
//! straight through the `GitService` trait rather than through a wrapper
//! layer, since there's no shared multi-step orchestration to hide (each
//! is a single git call).

use crate::GitError;
use crate::service::{BranchOps, PatchOps, StashOps, StashOptions};

/// The two switches Magit's stash popup binds, `-u` and `-a`.
#[derive(Default, Clone, Copy)]
pub struct Switches {
    pub include_untracked: bool,
    pub all: bool,
}

fn stash_with<S: StashOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
    keep_index: bool,
) -> Result<(), GitError> {
    service.stash_push(&StashOptions {
        // An empty prompt means "let git name it", matching Magit's own
        // behaviour of falling back to "WIP on <branch>".
        message: (!message.is_empty()).then_some(message),
        include_untracked: switches.include_untracked,
        all: switches.all,
        keep_index,
    })
}

/// `z`: stash both the index and the working tree.
pub fn push<S: StashOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    stash_with(service, switches, message, false)
}

/// `x`: stash everything but leave staged content staged, so the next
/// commit can still be made from the index.
pub fn push_keeping_index<S: StashOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    stash_with(service, switches, message, true)
}

/// `Z`: record a stash without disturbing the working tree - stash, then
/// immediately re-apply. `stash@{0}` is the one just created, since a push
/// always lands at the top of the stack.
pub fn snapshot<S: StashOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    push(service, switches, message)?;
    service.stash_apply(0)
}

pub fn apply<S: StashOps + ?Sized>(service: &S, index: u32) -> Result<(), GitError> {
    service.stash_apply(index)
}

pub fn pop<S: StashOps + ?Sized>(service: &S, index: u32) -> Result<(), GitError> {
    service.stash_pop(index)
}

pub fn drop<S: StashOps + ?Sized>(service: &S, index: u32) -> Result<(), GitError> {
    service.stash_drop(index)
}

/// `b`: a new branch at the commit the stash was made on, with the stash
/// applied and dropped if it applies cleanly. Magit's `magit-stash-branch`,
/// which is `git stash branch` and nothing else.
pub fn branch<S: StashOps + ?Sized>(service: &S, index: u32, name: &str) -> Result<(), GitError> {
    service.stash_branch(index, name)
}

/// `B`: the same, except the branch starts *here* rather than where the
/// stash was made. Magit spells it out as two commands - `checkout -b` then
/// apply - because `git stash branch` offers no choice of start point.
pub fn branch_here<S: StashOps + BranchOps + ?Sized>(
    service: &S,
    index: u32,
    name: &str,
) -> Result<(), GitError> {
    service.create_branch_and_checkout(name, None)?;
    service.stash_apply(index)
}

/// `f`: a patch from the stash's own diff - `magit-stash-format-patch`,
/// which is `git stash show -p <stash>` (not `git format-patch` at all,
/// unlike `W c`'s row of the same name) written to a computed filename.
/// `3` is git's own default context, matching real Magit passing none.
pub fn format_patch<S: StashOps + PatchOps + ?Sized>(
    service: &S,
    index: u32,
) -> Result<(), GitError> {
    let file = service.stash_patch_filename(index)?;
    service.write_patch(&crate::types::PatchSource::Stash(index), 3, &file)
}
