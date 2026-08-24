//! `b`/Branch transient's two implemented actions: checkout and
//! create-and-checkout.

use crate::GitError;
use crate::service::{BranchOps, ConfigOps, MergeOps};

/// `b`: checkout an existing branch or arbitrary revision.
pub fn do_checkout<S: BranchOps + ?Sized>(service: &S, target: &str) -> Result<(), GitError> {
    service.checkout(target)
}

/// `c`: create a new branch at HEAD and check it out.
pub fn do_create_and_checkout<S: BranchOps + ?Sized>(
    service: &S,
    name: &str,
) -> Result<(), GitError> {
    service.create_branch_and_checkout(name, None)
}

/// `k`: delete a branch. Deliberately not forced - `git branch -d` refuses
/// to drop commits that aren't merged anywhere, and that refusal now
/// reaches the status row, so the failure explains itself. Magit offers a
/// force retry after the refusal; wagit doesn't yet.
pub fn delete<S: BranchOps + ?Sized>(service: &S, name: &str) -> Result<(), GitError> {
    service.delete_branch(name)
}

/// `m`: rename `from` to `to`.
pub fn rename<S: BranchOps + ?Sized>(service: &S, from: &str, to: &str) -> Result<(), GitError> {
    service.rename_branch(from, to)
}

/// `u`: does `branch` already have an upstream configured - mirrors
/// `magit--git-branch:upstream`'s own `transient-init-value`, which
/// resolves the infix's cached value from `branch.<name>.remote` *and*
/// `.merge` both being set, not from `@{upstream}` actually resolving (a
/// configured-but-gone upstream still counts, matching the refs buffer's
/// own `[gone]` handling elsewhere in this codebase).
pub fn has_upstream<S: ConfigOps + ?Sized>(service: &S, branch: &str) -> bool {
    service
        .config_string(&format!("branch.{branch}.remote"))
        .is_some()
        && service
            .config_string(&format!("branch.{branch}.merge"))
            .is_some()
}

/// `u`: set or unset `branch`'s upstream - `magit-set-upstream-branch`.
pub fn set_upstream<S: BranchOps + ?Sized>(
    service: &S,
    branch: &str,
    upstream: Option<&str>,
) -> Result<(), GitError> {
    service.set_upstream(branch, upstream)
}

/// The `b` step's candidate list - local + remote-tracking branches, most
/// recently updated first. Falls back to an empty list (rather than
/// propagating the error through `Command`'s infallible `items` signature)
/// on failure; the step still accepts arbitrary typed text either way.
pub fn checkout_candidates<S: BranchOps + ?Sized>(service: &S) -> Vec<String> {
    service.list_branches_by_recency().unwrap_or_default()
}

/// `magit-read-local-branch`'s candidates - local branches only, unlike
/// `checkout_candidates`. `branch.<name>.*` config only ever applies to a
/// local branch, so a picker choosing which one to configure (`C`'s
/// re-prompt) shouldn't offer a remote-tracking one alongside it.
pub fn local_branch_candidates<S: BranchOps + ?Sized>(service: &S) -> Vec<String> {
    service.list_local_branches().unwrap_or_default()
}

/// `x` in the branch popup, `b` in the reset popup - magit's
/// `magit-branch-reset`, which reads a branch and then the ref to move it
/// to.
///
/// The branch you are *standing on* can't be moved by rewriting its ref
/// alone: the index and worktree would still hold the old commit's
/// content. Magit resets hard in that case and only rewrites the ref for
/// any other branch, and this is that decision - which is why `current` is
/// passed in rather than read back out of the service. The popup already
/// knows it.
pub fn reset<S: BranchOps + MergeOps + ?Sized>(
    service: &S,
    branch: &str,
    to: &str,
    current: &str,
) -> Result<(), GitError> {
    if branch == current {
        crate::reset::hard(service, to)
    } else {
        service.set_branch_ref(branch, to)
    }
}
