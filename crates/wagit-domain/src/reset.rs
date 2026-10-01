//! The reset transient's actions - magit's `Reset this` group.
//!
//! Magit does not confirm any of these, `--hard` included: it bolds the
//! word "Hard" in the prompt and leaves it there. wagit can't bold a
//! prompt, so the wording carries the warning instead. Worth knowing before
//! adding a `PendingAction` here - it would be wagit's invention, not
//! parity.

use crate::GitError;
use crate::service::{BranchOps, MergeOps, ResetMode};

/// `m`: HEAD and index, leaving the worktree alone.
pub fn mixed<S: MergeOps + ?Sized>(service: &S, target: &str) -> Result<(), GitError> {
    service.reset(ResetMode::Mixed, target)
}

/// `s`: HEAD only - the index keeps what was staged.
pub fn soft<S: MergeOps + ?Sized>(service: &S, target: &str) -> Result<(), GitError> {
    service.reset(ResetMode::Soft, target)
}

/// `h`: HEAD, index and worktree. The one that discards work.
pub fn hard<S: MergeOps + ?Sized>(service: &S, target: &str) -> Result<(), GitError> {
    service.reset(ResetMode::Hard, target)
}

/// `k`: HEAD and index, refusing rather than discarding when uncommitted
/// changes would be lost - which is what makes it the safe counterpart to
/// `hard`.
pub fn keep<S: MergeOps + ?Sized>(service: &S, target: &str) -> Result<(), GitError> {
    service.reset(ResetMode::Keep, target)
}

/// `i`: the index alone, leaving HEAD and the worktree where they are.
pub fn index<S: MergeOps + ?Sized>(service: &S, target: &str) -> Result<(), GitError> {
    service.reset(ResetMode::Index, target)
}

/// `w`: not a reset either - `magit-reset-worktree` reads the target's
/// tree into a *temporary* index and checks that out over the working
/// tree, so HEAD and the real index are left exactly where they were.
///
/// One service call rather than the three git invocations it takes,
/// because the temporary index file is infra's to name, place and delete
/// - the domain has no business knowing where a git directory is.
pub fn worktree<S: MergeOps + ?Sized>(service: &S, target: &str) -> Result<(), GitError> {
    service.reset_worktree(target)
}

/// `f`: not a reset at all - `magit-file-checkout`, restoring one path
/// from another revision into the worktree and index. HEAD and every
/// other path are left untouched.
pub fn checkout_file<S: BranchOps + ?Sized>(
    service: &S,
    rev: &str,
    file: &str,
) -> Result<(), GitError> {
    service.checkout_file(rev, file)
}
