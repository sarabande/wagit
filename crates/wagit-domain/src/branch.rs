//! `b`/Branch transient's two implemented actions: checkout and
//! create-and-checkout.

use crate::GitError;
use crate::service::{BranchOps, ConfigOps, MergeOps, RefsOps, RemoteOps, StashOps, StatusOps};

/// `b`: checkout an existing branch or arbitrary revision.
pub fn do_checkout<S: BranchOps + ?Sized>(service: &S, target: &str) -> Result<(), GitError> {
    service.checkout(target)
}

/// `c`: create `name` at `start_point` and check it out -
/// `magit-branch-and-checkout`, which reads the same two arguments `n`
/// does.
///
/// **A stash starting point is a different command, not a different
/// argument.** `git stash branch` creates the branch at the commit the
/// stash was *made on* and applies the stash onto it; `checkout -b` at a
/// `stash@{N}` would land on the stash commit itself, whose tree is the
/// stashed state with the stash's own parents - a different result that
/// also leaves the stash undropped.
///
/// Magit follows the `checkout -b` arm - and only that arm - with
/// `magit-branch-maybe-adjust-upstream`, which wagit does not reproduce
/// for the same reason [`create`] does not: both options it consults
/// (`magit-branch-prefer-remote-upstream` and
/// `magit-branch-adjust-remote-upstream-alist`) are unset in this
/// machine's Doom and it is called without `force`, so every clause
/// evaluates to nil and it issues no command. Checked against
/// `magit-get-indirect-upstream-branch` rather than assumed from the
/// sibling.
pub fn create_and_checkout<S: BranchOps + StashOps + ?Sized>(
    service: &S,
    name: &str,
    start_point: &str,
) -> Result<(), GitError> {
    match crate::stash::index_of(start_point) {
        Some(index) => service.stash_branch(index, name),
        None => service.create_branch_and_checkout(name, Some(start_point)),
    }
}

/// `n`: create a branch at `start_point` and leave `HEAD` where it is.
///
/// Magit follows the creation with `magit-branch-maybe-adjust-upstream`,
/// which wagit deliberately does not reproduce - and that is a reading of
/// the elisp, not an omission. Both options that function consults
/// (`magit-branch-prefer-remote-upstream` and
/// `magit-branch-adjust-remote-upstream-alist`) default to nil and are
/// unset in the reference machine's Doom, and it is called without its `force`
/// argument, so both of its clauses evaluate to nil and it issues no
/// command at all. Whatever upstream the new branch ends up with is git's
/// own `branch.autoSetupMerge` doing it, which `git branch` honours here
/// exactly as it does on the command line.
pub fn create<S: BranchOps + ?Sized>(
    service: &S,
    name: &str,
    start_point: &str,
) -> Result<(), GitError> {
    service.create_branch(name, start_point)
}

/// `magit-read-starting-point`'s candidates: `HEAD`, then every refname,
/// then the git dir's own `*_HEAD` files - in that order, which is the
/// order magit `nconc`s them in.
pub fn starting_point_candidates<S: RefsOps + ?Sized>(service: &S) -> Vec<String> {
    let mut candidates = vec!["HEAD".to_string()];
    candidates.extend(service.list_refnames().unwrap_or_default());
    candidates.extend(service.head_pseudo_refs());
    candidates
}

/// `magit-branch--read-name`'s candidates. Magit's list is
/// `magit-branch-name-suggestions` (nil by default) minus the names
/// already taken, plus one more: when the starting point is a
/// remote-tracking branch, the part of its name after the first slash.
/// With the option at its default that one suggestion is the whole list.
///
/// "Is a remote-tracking branch" is `magit-remote-branch-p`, which asks
/// `git show-ref` whether a matching ref *exists* - it does not consult
/// the configured remotes at all. That distinction is easy to get wrong,
/// because the neighbouring `magit-split-branch-name` (used by
/// `magit-branch-maybe-adjust-upstream`, not here) does iterate
/// `magit-list-remotes`: a first cut of this borrowed that logic and so
/// declined to suggest anything for a `refs/remotes/<name>/...` ref left
/// behind by a remote that no longer exists, where magit suggests as
/// usual. Asking whether the ref is there answers the question magit
/// actually asks, and rules out a local branch with a slash in it by the
/// same stroke.
pub fn branch_name_suggestions<S: BranchOps + ?Sized>(
    service: &S,
    start_point: &str,
) -> Vec<String> {
    let Some((remote, branch)) = start_point.split_once('/') else {
        return Vec::new();
    };
    let taken = service.list_local_branches().unwrap_or_default();
    service
        .list_remote_branches(remote)
        .unwrap_or_default()
        .into_iter()
        .find(|candidate| candidate == branch)
        .filter(|candidate| !taken.contains(candidate))
        .into_iter()
        .collect()
}

/// `k`: delete branches - `magit-branch-delete`'s body, once its reader
/// has settled what to delete and whether to force.
///
/// **The checked-out branch is dropped from a set rather than refused**,
/// which is `(setq branches (delete (magit-get-current-branch) branches))`
/// in the `(length> branches 1)` arm - and *only* there. A single branch
/// that is the current one goes to git as it always did: magit's own
/// single arm offers to detach `HEAD` or check out another branch first,
/// which wagit does not port, so git's refusal is the answer.
///
/// One invocation for the whole set, as magit's `(magit-run-git "branch"
/// (if force "-D" "-d") branches)` is - not a loop, so a set that git
/// refuses is refused as a set.
pub fn delete<S: BranchOps + ?Sized>(
    service: &S,
    names: &[String],
    force: bool,
) -> Result<(), GitError> {
    let current = if names.len() > 1 {
        service.current_branch()
    } else {
        None
    };
    let names: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|name| Some(*name) != current.as_deref())
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    service.delete_branches(&names, force)
}

/// `magit-branch-merged-p` with no TARGET (magit-git.el:2002), which is
/// how `magit-branch-delete` calls it.
///
/// Two conditions, and the first applies **only when the branch has an
/// upstream**: it must be an ancestor of that upstream *as well as* of the
/// target. The target defaults to the current branch, and on a detached
/// `HEAD` there is none - the docstring says "then always return nil", and
/// the `cond-let` gets there by binding nil and falling through, so every
/// branch reads as unmerged.
pub fn merged<S: BranchOps + RefsOps + ?Sized>(service: &S, branch: &str) -> bool {
    let into_upstream = match upstream_of(service, branch) {
        Some(upstream) => service.is_ancestor(branch, &upstream),
        None => true,
    };
    into_upstream
        && service
            .current_branch()
            .is_some_and(|target| service.is_ancestor(branch, &target))
}

/// `magit-get-upstream-branch` for an arbitrary branch, from the one
/// listing the port already offers.
fn upstream_of<S: BranchOps + ?Sized>(service: &S, branch: &str) -> Option<String> {
    service
        .branch_upstreams()
        .unwrap_or_default()
        .into_iter()
        .find(|(name, _)| name == branch)
        .and_then(|(_, upstream)| upstream)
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

/// `magit-read-other-local-branch`'s candidates: local branches with the
/// one checked out removed. Its `exclude` argument defaults to the current
/// branch, and three rows read through it - absorb, dissolve, and
/// `magit-update-default-branch`'s "which was the old default" - so the
/// rule lives here rather than in whichever popup asked first.
pub fn other_local_branch_candidates<S: BranchOps + ?Sized>(service: &S) -> Vec<String> {
    let current = service.current_branch();
    local_branch_candidates(service)
        .into_iter()
        .filter(|branch| Some(branch.as_str()) != current.as_deref())
        .collect()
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

/// What `b l`'s one answer turned out to name - `magit-branch-checkout`'s
/// own `cond`, whose three arms are three different commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckoutChoice {
    /// An existing local branch: check it out, nothing else.
    Existing(String),
    /// A remote branch: create a local branch of its bare name starting
    /// there. Magit also configures that remote as the new branch's push
    /// target - see `checkout_new`.
    Tracking { branch: String, start_point: String },
    /// A name that is neither, which magit follows with a second read for
    /// the starting point.
    New(String),
}

/// The two lists `magit-branch-checkout` builds in its `interactive`, kept
/// together because its `cond` then asks which one the answer came from.
///
/// One read builds both. Magit's are lexically in scope when it classifies;
/// wagit re-reads at dispatch time instead, which can only be *fresher*
/// than magit's.
pub struct CheckoutLists {
    local: Vec<String>,
    current: Option<String>,
    remote: Vec<String>,
}

/// Magit's `(substring choice (match-end 0))` against `"[^/]+/"` - the
/// name past the **first** slash.
///
/// Deliberately not `split_remote_branch`, which resolves the remote
/// against the configured list: this function is spelled the other way in
/// magit, and the two disagree for a remote whose own name holds a slash
/// (`my/remote/feature` gives the branch `remote/feature` here and
/// `feature` there). Magit's own inconsistency, reproduced rather than
/// tidied - `checkout_new` uses the configured-remote form for the push
/// target, exactly as `magit-branch-checkout`'s sentinel does.
fn past_first_slash(name: &str) -> Option<&str> {
    name.split_once('/')
        .map(|(_, rest)| rest)
        .filter(|rest| !rest.is_empty())
}

/// `magit-branch-checkout`'s candidates: every local branch but the one
/// checked out, then every remote branch whose bare name is not already a
/// local branch.
///
/// `origin/HEAD` needs no exclusion of its own, though magit excludes it
/// explicitly: `list_remote_branches` drops symbolic refs at the port
/// (`SYMREF_FORMAT`), which is where that ref is filtered already.
pub fn checkout_lists<S: BranchOps + RemoteOps + ?Sized>(service: &S) -> CheckoutLists {
    let local = service.list_local_branches().unwrap_or_default();
    let remote = service
        .list_remotes()
        .unwrap_or_default()
        .into_iter()
        .flat_map(|remote| {
            service
                .list_remote_branches(&remote)
                .unwrap_or_default()
                .into_iter()
                .map(move |branch| format!("{remote}/{branch}"))
        })
        .filter(|full| past_first_slash(full).is_some_and(|bare| !local.iter().any(|l| l == bare)))
        .collect();
    CheckoutLists {
        current: service.current_branch(),
        local,
        remote,
    }
}

impl CheckoutLists {
    /// The picker's list, in magit's own order: locals first.
    pub fn candidates(&self) -> Vec<String> {
        self.local
            .iter()
            .filter(|branch| Some(branch.as_str()) != self.current.as_deref())
            .chain(self.remote.iter())
            .cloned()
            .collect()
    }

    /// Magit's `cond`, in its order: remote before local, so a name that
    /// is somehow both is treated as the remote it was offered as.
    ///
    /// The local arm tests the **full** list, current branch included -
    /// that one is not offered, but `magit-branch-checkout` reads with
    /// REQUIRE-MATCH nil, so it can still be typed, and checking out the
    /// branch you are on is what magit then does.
    pub fn classify(&self, answer: &str) -> CheckoutChoice {
        if self.remote.iter().any(|r| r == answer) {
            return CheckoutChoice::Tracking {
                branch: past_first_slash(answer)
                    .expect("a remote candidate is prefixed")
                    .to_string(),
                start_point: answer.to_string(),
            };
        }
        if self.local.iter().any(|l| l == answer) {
            return CheckoutChoice::Existing(answer.to_string());
        }
        CheckoutChoice::New(answer.to_string())
    }
}

/// `magit-anything-modified-p`: staged or unstaged changes to *tracked*
/// files - `git diff --quiet --cached` or `git diff --quiet` failing.
/// Untracked files are not modifications to anything and neither command
/// reports one; a conflicted path is one, and arrives here as an unstaged
/// entry the same way `git diff` reports it.
///
/// A live read rather than a look at whatever the buffer last showed, as
/// magit's own two `git diff`s are: the answer decides whether a checkout
/// is refused, and a stale yes or no there is a wrong refusal or a wrong
/// clobber.
pub fn anything_modified<S: StatusOps + ?Sized>(service: &S) -> Result<bool, GitError> {
    let (_, _, unstaged, staged) = service.status()?;
    Ok(!unstaged.is_empty() || !staged.is_empty())
}

/// `magit-branch-checkout`'s second and third arms, which run the same
/// command: create `branch` at `start_point` and check it out.
///
/// Two things happen around the checkout, both magit's:
///
/// - It **refuses on a dirty worktree**: `(when (magit-anything-modified-p
///   t) (user-error "Cannot checkout when there are uncommitted
///   changes"))`. The no-start-point arm (an existing branch) has no such
///   guard, as `git checkout` itself has none.
/// - When the start point is a remote branch whose own name matches the
///   new branch, it **configures that remote as the push target**, unless
///   `remote.pushDefault` already names it. This is the sentinel magit
///   attaches to the async checkout, and the reason `b l` on a remote
///   branch is more than `git checkout -b`.
///
/// The push-target half resolves the remote through the configured list
/// (`split_remote_branch`), where the branch name came from the first
/// slash - see `past_first_slash` for why those two disagree on purpose.
pub fn checkout_new<S: BranchOps + StatusOps + RemoteOps + ConfigOps + ?Sized>(
    service: &S,
    branch: &str,
    start_point: &str,
) -> Result<(), GitError> {
    if anything_modified(service)? {
        return Err(GitError::Refused(
            "Cannot checkout when there are uncommitted changes".to_string(),
        ));
    }
    service.create_branch_and_checkout(branch, Some(start_point))?;
    if let Some((remote, remote_branch)) = crate::push::split_remote_branch(service, start_point)
        && remote_branch == branch
        && service.config_string("remote.pushDefault").as_deref() != Some(remote.as_str())
    {
        service.config_set(&format!("branch.{branch}.pushRemote"), Some(&remote), false)?;
    }
    Ok(())
}

/// `b s` new spin-off and `b S` new spin-out - `magit--branch-spinoff`,
/// which both rows are, differing only in `checkout`.
///
/// "Create and checkout a new branch starting at and tracking the current
/// branch. That branch in turn is reset to the last commit it shares with
/// its upstream." Spin-*out* does the same and stays where it is.
///
/// **A dirty worktree turns spin-out into spin-off.** Magit says so out
/// loud (`Staying on HEAD due to uncommitted changes`) and then sets
/// `checkout` - the alternative, resetting the branch you are standing
/// on, would take the uncommitted work with it. The caller gets the
/// message back to show, since it is the only sign the row did something
/// other than what its name says.
///
/// Two of magit's branches are not ported, both because they cannot fire
/// here:
///
/// * `FROM` - resetting to `<from>^` rather than to the merge base - is
///   read from a *region* of commits, and wagit has no region.
/// * `magit-get-indirect-upstream-branch`, which would set the new
///   branch's upstream to a *remote* one, is gated on
///   `magit-branch-prefer-remote-upstream`. That defaults to nil and the
///   reference configuration does not set it, so the whole `and` is nil.
pub fn spinoff<S: BranchOps + StatusOps + MergeOps + RefsOps + ?Sized>(
    service: &S,
    name: &str,
    checkout: bool,
) -> Result<Option<&'static str>, GitError> {
    if service
        .list_local_branches()
        .unwrap_or_default()
        .iter()
        .any(|branch| branch == name)
    {
        // Magit's own wording - "spin off" even when the row was `S`,
        // since both go through this one function. `Refused`, not
        // `Command`: magit raises this with `user-error` before running
        // anything, and `Command`'s Display would report a git failure
        // where no git command was reached.
        return Err(GitError::Refused(format!(
            "Cannot spin off {name}.  It already exists"
        )));
    }

    let mut note = None;
    let mut checkout = checkout;
    if !checkout && anything_modified(service)? {
        note = Some("Staying on HEAD due to uncommitted changes");
        checkout = true;
    }

    let Some(current) = service.current_branch() else {
        // Detached or unborn: magit creates the branch where HEAD is and
        // has nothing to reset, there being no branch to move back.
        if checkout {
            service.create_branch_and_checkout(name, None)?;
        } else {
            service.create_branch(name, "HEAD")?;
        }
        return Ok(note);
    };

    let tracked = service.abbrev_ref(&format!("{current}@{{upstream}}"));
    if checkout {
        service.create_branch_and_checkout(name, Some(&current))?;
    } else {
        service.create_branch(name, &current)?;
    }

    // Nothing to move back without an upstream: "If the current branch has
    // no upstream or no unpushed commits, then the new branch is created
    // anyway and the previously current branch is not touched."
    let Some(tracked) = tracked else {
        return Ok(note);
    };
    let base = service.merge_base(&current, &tracked)?;
    if service.rev_parse(&base)? == service.rev_parse(&current)? {
        // `(not (magit-rev-eq base current))` - nothing unpushed, so
        // there is nothing to spin off.
        return Ok(note);
    }
    if checkout {
        // The source branch is no longer checked out, so its ref moves
        // directly - with magit's own reflog reason, which the reflog
        // buffer shows in its action column.
        service.update_ref(
            &format!("refs/heads/{current}"),
            &base,
            &format!("reset: moving to {base}"),
            // `magit--branch-spinoff` passes no old value - unlike
            // `magit--cherry-move`, which does.
            None,
        )?;
    } else {
        service.reset(crate::service::ResetMode::Hard, &base)?;
    }
    Ok(note)
}

#[cfg(test)]
mod checkout_tests {
    use super::*;

    fn lists() -> CheckoutLists {
        CheckoutLists {
            local: vec!["main".into(), "feature".into()],
            current: Some("main".into()),
            remote: vec!["origin/other".into()],
        }
    }

    #[test]
    fn the_current_branch_is_offered_by_neither_list() {
        assert_eq!(lists().candidates(), vec!["feature", "origin/other"]);
    }

    #[test]
    fn each_arm_of_the_cond_answers_for_its_own_list() {
        let lists = lists();
        assert_eq!(
            lists.classify("origin/other"),
            CheckoutChoice::Tracking {
                branch: "other".into(),
                start_point: "origin/other".into(),
            }
        );
        assert_eq!(
            lists.classify("feature"),
            CheckoutChoice::Existing("feature".into())
        );
        assert_eq!(
            lists.classify("brand-new"),
            CheckoutChoice::New("brand-new".into())
        );
    }

    /// Typed rather than picked: the current branch is not a candidate but
    /// is still a local branch, and magit checks it out rather than
    /// treating the name as new.
    #[test]
    fn the_current_branch_typed_in_is_still_an_existing_one() {
        assert_eq!(
            lists().classify("main"),
            CheckoutChoice::Existing("main".into())
        );
    }
}

/// `magit-get-previous-branch`: the branch checked out before this one.
///
/// Walks `@{-1}`, `@{-2}`, ... and stops at the first that resolves to a
/// local branch other than the current one.
///
/// **A deleted branch ends the walk rather than being skipped.** The
/// docstring's "still exists" reads like a skip, but the check is git's
/// own: once the branch an entry names is gone, `@{-N}` fails to resolve
/// at all, magit's `cond` falls through and the `while` exits with `prev`
/// nil. Nothing further back is ever reached. Verified against real git
/// (`fatal: ambiguous argument '@{-1}'`), because the skip reading is the
/// natural one and it is wrong.
///
/// `magit-rev-branch` is applied to the *resolved commit*, not to the
/// `@{-N}` spec - which is why an entry can resolve and still contribute
/// nothing, when the commit it names is no branch's tip.
pub fn previous_branch<S: RefsOps + BranchOps + ?Sized>(service: &S) -> Option<String> {
    let start = std::time::Instant::now();
    previous_branch_within(service, || start.elapsed() > PREVIOUS_BRANCH_TIMEOUT)
}

/// `magit-get-previous-branch-timeout`. Reached only on a reflog long
/// enough for the walk to be slow; ordinary repositories stop when `@{-N}`
/// runs out.
const PREVIOUS_BRANCH_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);

/// The walk itself, with magit's timeout as a predicate rather than a
/// clock read.
///
/// **The clock is real and stays**, because magit's own is: the timeout is
/// a wall clock there too (`(> (- (float-time) t0) ...)`), and swapping it
/// for an iteration bound would refuse a walk magit completes and complete
/// one magit refuses, depending on the reflog. What does not have to stay
/// is *reading* the clock in the middle of the walk, which is what made
/// this the one use case a fake could not drive: a fake whose `rev_parse`
/// always resolves has no other way to stop, so the test either spun for
/// half a second or could not be written. Splitting the predicate out
/// leaves `previous_branch` a two-line wrapper whose only untested part is
/// `Instant::now()`.
pub fn previous_branch_within<S: RefsOps + BranchOps + ?Sized>(
    service: &S,
    mut expired: impl FnMut() -> bool,
) -> Option<String> {
    let current = service.current_branch();
    for i in 1.. {
        if expired() {
            return None;
        }
        let commit = service.rev_parse(&format!("@{{-{i}}}")).ok()?;
        match service.rev_branch(&commit) {
            Some(branch) if Some(&branch) != current.as_ref() => return Some(branch),
            _ => continue,
        }
    }
    None
}
