//! `A h`/`A d`/`A n`/`A s` - `magit--cherry-move` and the guards
//! `magit--cherry-move-read-args` puts in front of it.
//!
//! Four rows, one function, four argument sets. What differs between them
//! is only which branch is `src`, which is `dst`, whether `dst` has to be
//! created first, and whether the row ends up standing on it.

use crate::GitError;
use crate::service::{
    BranchOps, CherryPickOptions, RebaseOps, RebaseOptions, RefsOps, SequencerOps,
};

/// Magit's `AWAY` argument, which decides both which reader the row uses
/// and which way its reachability guard points.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    /// `h` Harvest - the commit comes *to* the current branch, so it must
    /// not already be reachable from HEAD.
    Toward,
    /// `d`/`n`/`s` - the commit leaves the current branch, so it has to be
    /// on it.
    Away,
}

/// `magit--cherry-move`'s arguments, minus the commit itself (which comes
/// in on [`CherryPickOptions::commit`], since the cherry-pick needs it
/// anyway).
pub struct Move<'a> {
    /// The branch the commit is taken *off*.
    ///
    /// `None` is magit's `(if (not src) ...)` early exit, reached only by
    /// harvest and only when `magit-list-containing-branches` came back
    /// empty: no branch holds the commit, so there is nothing to remove it
    /// from and the row is a plain cherry-pick.
    pub src: Option<&'a str>,
    pub dst: &'a str,
    /// Where to create `dst`, when it is not a branch yet - the spin rows'
    /// third answer. Ignored when `dst` already exists.
    pub start_point: Option<&'a str>,
    /// Whether the row ends standing on `dst` rather than on `src`.
    pub checkout_dst: bool,
}

/// `magit--cherry-move-read-args`' two refusals, which magit raises while
/// reading rather than while running.
///
/// **wagit raises them later than magit does.** Magit checks between
/// reading the commit and reading the destination, so a bad commit is
/// refused before it asks anything else; a `Step` has no validation hook,
/// so wagit asks the whole sequence and refuses at submit. The wording and
/// the outcome are magit's - no git command runs either way - but the
/// question count differs. Giving `Step` a validating hook is the same
/// shape of engine change as #47 and belongs to that decision, not here.
pub fn guard<S: BranchOps + RefsOps + ?Sized>(
    service: &S,
    commit: &str,
    verb: &str,
    direction: Direction,
    allow_detached: bool,
) -> Result<String, GitError> {
    // `(or (magit-get-current-branch) (and allow-detached (magit-rev-parse "HEAD")))`
    // - only donate passes ALLOW-DETACHED, because it is the one row that
    // does not need a branch to move the commit off.
    let current = service.current_branch().or_else(|| {
        allow_detached
            .then(|| service.rev_parse("HEAD").ok())
            .flatten()
    });
    let Some(current) = current else {
        return Err(GitError::Refused(format!(
            "Cannot {verb} cherries while HEAD is detached"
        )));
    };
    let reachable = service.is_ancestor(commit, &current);
    match (direction, reachable) {
        (Direction::Toward, true) => Err(GitError::Refused(format!(
            "Cannot {verb} cherries that are reachable from HEAD"
        ))),
        (Direction::Away, false) => Err(GitError::Refused(format!(
            "Cannot {verb} cherries that are not reachable from HEAD"
        ))),
        _ => Ok(current),
    }
}

/// The branches that hold a commit - `magit-list-containing-branches`,
/// which harvest uses to work out which branch to take the commit *off*.
pub fn containing<S: BranchOps + ?Sized>(service: &S, commit: &str) -> Vec<String> {
    service.containing_branches(commit).unwrap_or_default()
}

/// `magit--cherry-move`. Create `dst` if it is not a branch, check it out
/// unless we are already on it, cherry-pick, then take the commit off
/// `src`.
pub fn cherry_move<S: BranchOps + RefsOps + SequencerOps + RebaseOps + ?Sized>(
    service: &S,
    mv: &Move,
    opts: &CherryPickOptions,
) -> Result<(), GitError> {
    let current = service.current_branch();
    if !is_branch(service, mv.dst) {
        service.create_branch(mv.dst, mv.start_point.unwrap_or("HEAD"))?;
        // `(when$ (magit-get-indirect-upstream-branch start-point) ...)`
        // would set the new branch's upstream to a *remote* one. It is
        // gated on `magit-branch-prefer-remote-upstream`, which defaults
        // to nil and which the reference configuration does not set, so
        // the whole `and` is nil and no `--set-upstream-to` follows. The
        // same clause is skipped, for the same reason, in
        // `branch::spinoff`.
    }
    if Some(mv.dst) != current.as_deref() {
        service.checkout(mv.dst)?;
    }

    service.cherry_pick(opts)?;

    // Magit removes the commits in a **process sentinel** gated on the
    // cherry-pick having exited 0. wagit is synchronous, so `?` is that
    // gate - and it has to stay a hard stop: moving `src` back after a
    // failed pick would drop the commits on the floor with nothing holding
    // them.
    let Some(src) = mv.src else {
        return Ok(());
    };

    // magit's `tip` is the **last** of the commits, which with no region
    // is also the only one - and then the head of `commits` (which `keep`
    // is the parent of) is the same revision.
    //
    // The empty case is unreachable: every caller passes a one-element
    // slice, the cherry-move rows reading one commit. `debug_assert!`
    // rather than a silent `Ok(())`, which is `dispatch::unhandled`'s own
    // call - an impossible input that quietly succeeds is the silent lie
    // this codebase prefers to fail loudly.
    let Some(tip) = opts.commits.last().copied() else {
        debug_assert!(false, "cherry_move with no commits");
        return Ok(());
    };
    let keep = format!("{tip}^");

    if rev_eq(service, tip, src)? {
        // The commit *is* the branch tip, so the branch can simply be
        // walked back - with the old value as a compare-and-swap, and with
        // magit's own reflog reason, which the reflog buffer reads as its
        // action column.
        //
        // **`src` need not name a ref.** Donate takes ALLOW-DETACHED, and
        // there `src` is the bare `rev-parse HEAD` sha, which
        // `magit-ref-fullname` answers nil for - magit then hands that nil
        // to `update-ref` and issues a malformed command. There is nothing
        // to move in that case anyway: checking `dst` out above already
        // ended the detached HEAD this would have walked back. So the
        // removal is skipped rather than reproduced, and the row returns
        // where it started, which is the same place magit's own failure
        // leaves it - minus the fabricated `refs/heads/<sha>` an
        // `unwrap_or_else` here used to try to write.
        if let Some(refname) = service.ref_fullname(src) {
            service.update_ref(
                &refname,
                &keep,
                &format!("reset: moving to {keep}"),
                Some(tip),
            )?;
        }
        if !mv.checkout_dst {
            service.checkout(src)?;
        }
        return Ok(());
    }

    // Otherwise the commits after it have to be replayed without it.
    // Magit drives `rebase -i <keep>` with a `GIT_SEQUENCE_EDITOR` that
    // greps the picked lines out of the todo; `rebase --onto <keep> <tip>`
    // is the same edit with no editor in it, which is the whole reason
    // these rows are portable (#25).
    service.checkout(src)?;
    service.rebase_subset(&keep, tip, &REPLAY)?;
    if mv.checkout_dst {
        service.checkout(mv.dst)?;
    }
    Ok(())
}

/// The rebase magit runs here takes none of the popup's arguments -
/// `(magit-run-git-sequencer "rebase" "-i" keep)` passes `args` nowhere.
const REPLAY: RebaseOptions<'static> = RebaseOptions {
    keep_empty: false,
    update_refs: false,
    committer_date_is_author_date: false,
    ignore_date: false,
    autosquash: false,
    autostash: false,
    no_verify: false,
    // Emphatically not: magit drives its own todo through a filtered
    // `GIT_SEQUENCE_EDITOR` here, and the whole reason these rows are
    // portable is that `--onto` needs no todo at all.
    interactive: false,
    rebase_merges: None,
    onto: "",
};

fn is_branch<S: BranchOps + ?Sized>(service: &S, name: &str) -> bool {
    service
        .list_local_branches()
        .unwrap_or_default()
        .iter()
        .any(|branch| branch == name)
}

/// Whether two revisions name the same commit - `magit-rev-eq`.
///
/// **Magit calls `magit-rev-equal` here, which is a different test**, and
/// the difference is deliberate rather than an oversight. `magit-rev-equal`
/// is `git diff --quiet A B`: it compares *trees*, where `magit-rev-eq`
/// compares ids. The two disagree only when a branch's tip has the same
/// tree as the commit but a different id - an empty commit on top, a
/// revert-and-reapply pair, a change made and put back.
///
/// In exactly that case magit's own next command cannot succeed. It runs
/// `update-ref <ref> <keep> <tip>`, whose third argument is a
/// compare-and-swap against `tip`; the branch is not at `tip` (that is
/// what "different id" means), so git refuses:
///
/// ```text
/// fatal: cannot lock ref 'refs/heads/main': is at 15a0865… but expected 37fcd3b…
/// ```
///
/// Checked against real git rather than reasoned about. So the tree test
/// only widens the walk-back arm to cases that error out and move nothing,
/// and wagit takes the replay arm there instead - the same call already
/// made a few lines below, where magit hands a nil refname to `update-ref`
/// and wagit declines to issue the malformed command.
fn rev_eq<S: RefsOps + ?Sized>(service: &S, a: &str, b: &str) -> Result<bool, GitError> {
    Ok(service.rev_parse(a)? == service.rev_parse(b)?)
}
