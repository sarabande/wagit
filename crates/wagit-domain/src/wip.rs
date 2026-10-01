//! `magit-wip-commit`, which `z r` runs: commit every tracked file to the
//! work-in-progress refs.
//!
//! Magit drives the same code from a pile of hooks (`magit-wip-mode` and
//! friends, on every save and around every apply); `z r` is its one manual
//! entry point, and the only one wagit has - the hooks belong to a
//! file-visiting editor, which wagit is not.
//!
//! **`magit-wip-merge-branch` is nil and stays nil.** It is a `defcustom`
//! that switches `magit-wip-update-wipref` from "reset the wip ref to the
//! branch tip" to "merge the branch into the wip ref", and the reference
//! configuration does not set it - so the merge arm is unreachable here.
//! It is left out rather than written as a branch nothing can take, the
//! same call [`super::rebase`] makes about `exact`.

use crate::GitError;
use crate::service::{RefsOps, WipOps};

/// `magit-wip-namespace`.
const NAMESPACE: &str = "refs/wip/";

/// The message `magit-wip-commit` uses without a prefix argument - which
/// is the only form wagit has, there being no numeric-prefix input
/// anywhere in it.
pub const MESSAGE: &str = "wip-save tracked files";

/// Which of the two refs a snapshot goes to. They differ in where the
/// tree comes from and in nothing else, which is why one function serves
/// both.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    /// `refs/wip/index/…` - the index, as `write-tree` reports it.
    Index,
    /// `refs/wip/wtree/…` - the worktree, through a temporary index.
    Worktree,
}

impl Side {
    fn segment(self) -> &'static str {
        match self {
            Side::Index => "index/",
            Side::Worktree => "wtree/",
        }
    }

    /// The word magit puts in its "start autosaving …" message.
    fn noun(self) -> &'static str {
        match self {
            Side::Index => "index",
            Side::Worktree => "worktree",
        }
    }
}

/// `magit--wip-ref`. `head` is what `magit-wip-get-ref` answered: a full
/// `refs/heads/<branch>`, or the literal `HEAD` on a detached one - so the
/// wip ref of `main` is `refs/wip/index/refs/heads/main`, refs/ and all.
pub fn wip_ref(side: Side, head: &str) -> String {
    let tail = if head.starts_with("refs/") {
        head
    } else {
        "HEAD"
    };
    format!("{NAMESPACE}{}{tail}", side.segment())
}

/// `magit-wip-commit`: both sides, index first.
pub fn commit<S: RefsOps + WipOps + ?Sized>(service: &S, message: &str) -> Result<(), GitError> {
    // `when-let`: no resolvable HEAD, nothing to snapshot. An unborn
    // branch takes this path rather than failing.
    let Some(head) = service.wip_head_ref() else {
        return Ok(());
    };
    snapshot(service, Side::Index, &head, message)?;
    snapshot(service, Side::Worktree, &head, message)
}

/// `magit-wip-commit-index`/`-worktree` and `magit-wip-update-wipref`, which
/// differ only in where the tree comes from.
fn snapshot<S: RefsOps + WipOps + ?Sized>(
    service: &S,
    side: Side,
    head: &str,
    message: &str,
) -> Result<(), GitError> {
    let wipref = wip_ref(side, head);
    let parent = parent_of(service, head, &wipref);
    let tree = match side {
        Side::Index => service.index_tree()?,
        // The worktree's tree is read *against the parent*, so a file the
        // wip ref already knows about is not re-added from scratch.
        Side::Worktree => service.worktree_tree(&parent)?,
    };

    // `magit-wip-update-wipref`'s first arm. Its guard is `(and (not
    // (equal parent wipref)) (or (not magit-wip-merge-branch) ...))`, and
    // the second disjunct is constantly true here - see the module note.
    // What it writes is an empty commit carrying the parent's own tree:
    // the wip ref starts *at* the branch tip rather than at the snapshot,
    // so the reflog reads as "started autosaving here, then these".
    let parent = if parent == wipref {
        parent
    } else {
        let start = format!("start autosaving {}", side.noun());
        let rev = service.commit_tree(&start, &format!("{parent}^{{tree}}"), &[&parent])?;
        service.update_wip_ref(&wipref, &rev, &start)?;
        wipref.clone()
    };

    // Nothing changed since the last snapshot, so there is nothing to
    // record - `z r` twice over writes one commit, not two.
    if !service.trees_differ(&parent, &tree) {
        return Ok(());
    }
    let rev = service.commit_tree(message, &tree, &[&parent])?;
    service.update_wip_ref(&wipref, &rev, message)
}

/// `magit-wip-get-parent`: continue from the wip ref when it is still
/// *ahead of or at* the branch, and start again from the branch when it
/// is not.
///
/// That second case is what keeps wip refs collectable. A branch that has
/// moved on leaves its old wip ref describing commits nobody can reach,
/// and rather than merging the two - which is the `magit-wip-merge-branch`
/// arm this configuration does not take - magit resets to the tip and
/// lets the old chain fall out of the reflog.
fn parent_of<S: RefsOps + WipOps + ?Sized>(service: &S, head: &str, wipref: &str) -> String {
    // Two *answers* being equal, not two failures being equally absent:
    // `.ok() == .ok()` made a double failure read as `None == None`, i.e.
    // reachable, which is the one thing this must never guess. Magit
    // compares a string against `magit-rev-verify`'s, and `ref` there has
    // already been verified by `magit-wip-get-ref`, so it cannot reach the
    // both-nil case at all.
    let reachable = service.rev_verify(wipref)
        && matches!(
            (service.merge_base(wipref, head), service.rev_parse(head)),
            (Ok(base), Ok(tip)) if base == tip
        );
    if reachable {
        wipref.to_string()
    } else {
        head.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branchs_wip_refs_carry_its_whole_refname() {
        assert_eq!(
            wip_ref(Side::Index, "refs/heads/main"),
            "refs/wip/index/refs/heads/main"
        );
        assert_eq!(
            wip_ref(Side::Worktree, "refs/heads/main"),
            "refs/wip/wtree/refs/heads/main"
        );
    }

    /// `magit-wip-get-ref` answers the literal `HEAD` when it is detached,
    /// and `magit--wip-ref`'s `and-let` refuses to make a `refs/heads/`
    /// name out of it.
    #[test]
    fn a_detached_head_snapshots_under_head_itself() {
        assert_eq!(wip_ref(Side::Index, "HEAD"), "refs/wip/index/HEAD");
    }
}
