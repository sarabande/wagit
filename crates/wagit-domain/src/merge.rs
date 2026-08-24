//! The merge transient's actions.
//!
//! Magit's merge popup is really two popups behind one key: its Arguments
//! and its seven merge rows are gated on `magit-merge-in-progress-p` being
//! false, and a second Actions group - just "Commit merge" and "Abort
//! merge" - replaces them while a merge is underway. wagit expresses that
//! with the transient engine's existing per-row `available` predicate
//! rather than a new mechanism; see `wagit_app::merge_actions`.

use crate::GitError;
use crate::service::{CommitOps, ConflictResolution, MergeOps, MergeOptions};
use crate::types::ConflictReason;

#[derive(Default, Clone, Copy)]
pub struct Switches {
    pub ff_only: bool,
    pub no_ff: bool,
}

fn merge_with<S: MergeOps + ?Sized>(
    service: &S,
    switches: Switches,
    target: &str,
    no_commit: bool,
    squash: bool,
) -> Result<(), GitError> {
    service.merge(&MergeOptions {
        ff_only: switches.ff_only,
        no_ff: switches.no_ff,
        no_commit,
        squash,
        target,
    })
}

/// `m`: merge `target` into the current branch.
pub fn merge<S: MergeOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    merge_with(service, switches, target, false, false)
}

/// `n`: merge but leave the result uncommitted, so it can be inspected
/// before it becomes history.
pub fn merge_nocommit<S: MergeOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    merge_with(service, switches, target, true, false)
}

/// `s`: take the other branch's changes without recording a merge commit.
pub fn merge_squash<S: MergeOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    merge_with(service, switches, target, false, true)
}

/// `a` while merging: throw the whole merge away and restore the
/// pre-merge worktree.
pub fn abort<S: MergeOps + ?Sized>(service: &S) -> Result<(), GitError> {
    service.merge_abort()
}

/// `m` while merging: record the merge commit, reusing the message git
/// already wrote to `MERGE_MSG` when the merge started - which is what
/// magit's "Commit merge" does by opening that message for editing.
pub fn commit_merge<S: CommitOps + ?Sized>(service: &S) -> Result<(), GitError> {
    service.commit(&crate::service::CommitOptions {
        no_edit: true,
        ..Default::default()
    })
}

/// Which side of a conflict to keep - magit's `[o]ur stage` / `[t]heir
/// stage` / `[c]onflict` prompt, reached with `k` on a conflicted file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Ours,
    Theirs,
    /// Put the markers back rather than choosing.
    Conflict,
}

/// Which of the three versions to keep for one conflict *region* - magit's
/// `smerge-keep-upper` / `-base` / `-lower`, reached with `k` on a hunk.
///
/// Deliberately not the same enum as [`Side`]: the file-level prompt offers
/// our/their/restore-conflict and the hunk-level one offers our/base/their.
/// That is magit's own split, between `magit-checkout-read-stage` and the
/// smerge prompt, and the two vocabularies genuinely differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    Ours,
    Base,
    Theirs,
}

/// `k` on a line inside a conflict: keep the side that line belongs to.
/// Magit's `smerge-keep-current`, except that wagit's rows already carry
/// which side they are - the combined-diff parser tagged them - so there is
/// nothing to search for.
pub fn keep_at<S: MergeOps + ?Sized>(
    service: &S,
    path: &str,
    line: u32,
    keep: Keep,
) -> Result<(), GitError> {
    service.keep_conflict_side(path, line, keep)
}

/// Whether the chosen side has no content for this path, in which case
/// resolving in its favour is a removal rather than a checkout.
///
/// Magit spells the same cases out as status-code pairs:
/// `--ours` with `?D ,_` or `?U ?A`, `--theirs` with `,_ ?D` or `?A ?U`.
/// Read as conflict reasons they say one thing - the side you picked
/// deleted the file, or never had it.
fn side_is_absent(side: Side, reason: ConflictReason) -> bool {
    matches!(
        (side, reason),
        (
            Side::Ours,
            ConflictReason::DeletedByUs | ConflictReason::AddedByThem
        ) | (
            Side::Theirs,
            ConflictReason::DeletedByThem | ConflictReason::AddedByUs
        ) | (Side::Ours | Side::Theirs, ConflictReason::BothDeleted)
    )
}

/// `k` on a conflicted file: keep one side, or restore the markers.
///
/// Taking a side also stages it - magit runs `checkout <side>` and then
/// `add -u`, so choosing is resolving. Restoring the conflict deliberately
/// does not stage, since it is the undo.
pub fn resolve<S: MergeOps + ?Sized>(
    service: &S,
    path: &str,
    reason: ConflictReason,
    side: Side,
) -> Result<(), GitError> {
    let how = match side {
        Side::Conflict => ConflictResolution::RestoreConflict,
        _ if side_is_absent(side, reason) => ConflictResolution::Remove,
        Side::Ours => ConflictResolution::Ours,
        Side::Theirs => ConflictResolution::Theirs,
    };
    service.resolve_conflict(path, how)
}
