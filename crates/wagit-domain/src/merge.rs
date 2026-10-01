//! The merge transient's actions.
//!
//! Magit's merge popup is really two popups behind one key: its Arguments
//! and its seven merge rows are gated on `magit-merge-in-progress-p` being
//! false, and a second Actions group - just "Commit merge" and "Abort
//! merge" - replaces them while a merge is underway. wagit expresses that
//! with the transient engine's existing per-row `available` predicate
//! rather than a new mechanism; see `wagit_app::merge_actions`.

use crate::GitError;
use crate::service::{
    BranchOps, CommitOps, ConfigOps, ConflictResolution, MergeOps, MergeOptions, PushOptions,
    PushTarget, RefsOps, RemoteOps, SyncOps,
};
use crate::types::ConflictReason;

#[derive(Default, Clone, Copy)]
pub struct Switches<'a> {
    pub ff_only: bool,
    pub no_ff: bool,
    pub strategy: Option<&'a str>,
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
        strategy: switches.strategy,
        edit: false,
        target,
    })
}

/// `e`, `magit-merge-editmsg`: merge and let the user edit the message.
///
/// ```elisp
/// (cl-pushnew "--no-ff" args :test #'equal)
/// (magit-run-git-with-editor "merge" "--edit" (delete "--ff-only" args) rev)
/// ```
///
/// Two of the popup's switches are decided for it rather than passed
/// through, and both follow from what the row is for: `--no-ff` goes *on*
/// and `--ff-only` comes *off*, because a fast-forward writes no commit and
/// so has no message to edit. Magit does not ask; it rewrites the
/// arguments and runs.
pub fn merge_editmsg<S: MergeOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    service.merge(&MergeOptions {
        ff_only: false,
        no_ff: true,
        no_commit: false,
        squash: false,
        strategy: switches.strategy,
        edit: true,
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

/// Magit's `magit-main-branch-names`, tried in order after
/// `init.defaultBranch`.
const MAIN_BRANCH_NAMES: &[&str] = &["main", "master", "trunk", "development"];

/// `magit-main-branch`: `init.defaultBranch` if a local branch by that name
/// exists, else the first of [`MAIN_BRANCH_NAMES`] that does.
///
/// Not a port method - it is two reads the service already offers and a
/// choice between them, which is the domain's kind of work.
pub fn main_branch<S: BranchOps + ConfigOps + ?Sized>(service: &S) -> Option<String> {
    let local = service.list_local_branches().ok()?;
    let configured = service.config_string("init.defaultBranch");
    configured
        .iter()
        .map(String::as_str)
        .chain(MAIN_BRANCH_NAMES.iter().copied())
        .find(|name| local.iter().any(|b| b == name))
        .map(str::to_string)
}

/// `magit-get-push-branch` with VERIFY: `branch.<branch>.pushRemote` or
/// `remote.pushDefault` - and only if `<remote>/<branch>` actually
/// resolves. Returns the remote alone, since that is all the push needs;
/// magit re-splits the joined name back apart at the call site
/// (`magit-split-branch-name`) for the same reason.
///
/// The verify half is what decides whether absorb pushes at all, so it is
/// not optional here the way magit's argument is.
fn push_remote_for<S: ConfigOps + RefsOps + ?Sized>(service: &S, branch: &str) -> Option<String> {
    let remote = service
        .config_string(&format!("branch.{branch}.pushRemote"))
        .or_else(|| service.config_string("remote.pushDefault"))?;
    service
        .rev_verify(&format!("{remote}/{branch}"))
        .then_some(remote)
}

/// Whether absorbing `branch` needs the extra question magit asks -
/// `magit--merge-absorb`'s `yes-or-no-p`, which fires only when the branch
/// being absorbed *is* the main branch.
///
/// Separate from [`absorb`] because the answer is the session's to collect:
/// a use case cannot open a modal, and running the merge first and asking
/// afterwards would be the wrong order.
pub fn absorb_needs_confirmation<S: BranchOps + ConfigOps + ?Sized>(
    service: &S,
    branch: &str,
) -> bool {
    main_branch(service).as_deref() == Some(branch)
}

/// `a` Absorb - `magit--merge-absorb`, minus the confirmation its caller
/// has already collected.
///
/// The order is magit's, and each step is conditional on the last
/// succeeding: force-push the branch to its push-remote *first* (so a pull
/// request tracking it does not get stuck on commits about to be rewritten
/// out of existence), then merge it, then unset its push-remote and delete
/// it. `?` is doing the sequencing that magit spells out with process
/// sentinels, and means a failed push leaves the branch intact.
///
/// The push only happens when the branch has a push-branch that resolves;
/// with none, magit goes straight to the merge.
///
/// **`magit--merge-absorb-1`'s pull-request arm is deliberately absent.**
/// It reads `branch.<branch>.pullRequest`, which only `forge-branch-pullreq`
/// ever writes, so without forge the config is never set and the arm is
/// unreachable - porting it would be dead code carrying a message format
/// nothing can produce.
pub fn absorb<S>(service: &S, branch: &str, switches: Switches) -> Result<(), GitError>
where
    S: MergeOps + BranchOps + ConfigOps + RefsOps + SyncOps + RemoteOps + ?Sized,
{
    if let Some(remote) = push_remote_for(service, branch) {
        // The same `magit-git-push` this crate implements for `P o`,
        // including its namespace rule: a target already covered by a
        // fetch refspec is pushed unqualified, a new one is qualified with
        // `refs/heads/`. Sharing it rather than approximating with
        // `rev_verify` - which an earlier cut did, and which disagrees for
        // a local branch shadowing the tracking name and for a
        // single-branch clone holding a ref no refspec covers.
        let target = format!("{remote}/{branch}");
        let Some((remote, refspec)) = crate::push::push_other_refspec(service, branch, &target)
        else {
            return Err(GitError::Refused(format!(
                "`{target}' doesn't have the form REMOTE/BRANCH"
            )));
        };
        service.push(&PushOptions {
            force_with_lease: true,
            force: false,
            no_verify: false,
            dry_run: false,
            tags: false,
            follow_tags: false,
            target: PushTarget::Refspecs {
                remote: &remote,
                refspecs: std::slice::from_ref(&refspec),
            },
        })?;
    }
    merge_with(service, switches, branch, false, false)?;
    service.config_set(&format!("branch.{branch}.pushRemote"), None, false)?;
    service.delete_branches(&[branch], true)
}

/// `d` Dissolve's first half - `magit-merge-dissolve` up to its branch.
///
/// Magit only goes on `when (zerop (magit-call-git "checkout" branch))`, so
/// a failed checkout stops before anything is absorbed rather than
/// absorbing into whatever is still checked out; `?` reproduces that.
///
/// It returns what to do next rather than doing it, because the two arms
/// differ in whether a question gets asked: absorbing a branch may need
/// `magit--merge-absorb`'s `yes-or-no-p`, and magit asks it *after* the
/// checkout. Detached, there is no branch to absorb or delete and magit
/// just merges the commit HEAD was on - reachable here because
/// `GIT_EDITOR=true` makes git take the message it already generated,
/// which is the same answer wagit gives every other merge.
pub fn dissolve_checkout<S>(service: &S, target: &str) -> Result<Dissolving, GitError>
where
    S: BranchOps + RefsOps + ?Sized,
{
    // HEAD is read *before* the checkout - afterwards it names the target -
    // but only on the arm that uses it. Magit reads it unconditionally
    // through `magit-git-string`, which returns nil rather than signalling,
    // so an unborn HEAD binds nil and the branch arm never looks. Reading
    // it eagerly with `?` instead aborted the whole command on a
    // commit-less repository, where `current_branch` is `Some` and the
    // value is never wanted.
    let current = service.current_branch();
    let Some(branch) = current else {
        let head = service.rev_parse("HEAD")?;
        service.checkout(target)?;
        return Ok(Dissolving::MergeDetached(head));
    };
    service.checkout(target)?;
    Ok(Dissolving::Absorb(branch))
}

/// What remains of a dissolve once the checkout has happened.
pub enum Dissolving {
    /// We were on a branch: absorb it, which may ask first.
    Absorb(String),
    /// Detached: merge the commit we were on, and there is no branch to
    /// unset a push-remote for or delete.
    MergeDetached(String),
}

/// The detached arm of `magit-merge-dissolve` - a plain merge of the commit
/// HEAD was on, with none of absorb's push/unset/delete tail.
pub fn merge_detached<S: MergeOps + ?Sized>(
    service: &S,
    head: &str,
    switches: Switches,
) -> Result<(), GitError> {
    merge_with(service, switches, head, false, false)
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
