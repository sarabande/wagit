//! The 3 stash-transient actions - unlike commit/push, these call
//! straight through the `GitService` trait rather than through a wrapper
//! layer, since there's no shared multi-step orchestration to hide (each
//! is a single git call).

use crate::GitError;
use crate::service::{BranchOps, PatchOps, StashOps, StashOptions, StatusOps, Untracked};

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

/// Whether a ref-spec names a stash, and which one.
///
/// **Two callers, and only one of them has a magit regex behind it.**
/// `b c`'s start-point dwim is `magit-branch-and-checkout`'s own
/// `"^stash@{[0-9]+}$"`, anchored at both ends as magit anchors it, so a
/// branch merely *named* like one (`stash@{0}x`, `stash@{0}}`) is not
/// mistaken for the real thing; `is_ascii_digit` is Elisp's `[0-9]`,
/// which is ASCII-only too. `d t` (#108) has no counterpart at all -
/// `magit-stash-show` hands the completing-read's string straight to
/// `git stash show` - so wagit parses there where magit does not. That
/// is harmless rather than a divergence: the picker is `Match::Exact`
/// over candidates the popup itself formats as `stash@{N}`, so the parse
/// cannot fail through the UI, and a spec that is not one is refused
/// instead of being guessed at.
///
/// Returns the index, since that is what the stash port takes - and **that
/// is where this stops being the regex**. A parse into `u32` rejects
/// `stash@{4294967296}`, which magit's regex matches and hands to git to
/// complain about, and renormalises `stash@{007}` to `stash@{7}` in the
/// argv. Both differ only in which error text you get for an index no
/// stash has.
///
/// No emptiness guard: `"".bytes().all(..)` is vacuously true, but the
/// parse that follows rejects it anyway, so an explicit check is one no
/// mutation can distinguish from its absence.
pub fn index_of(spec: &str) -> Option<u32> {
    let digits = spec.strip_prefix("stash@{")?.strip_suffix('}')?;
    digits
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| digits.parse().ok())
        .flatten()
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

/// What `magit-stash-save` leaves behind afterwards - its `keep`
/// argument, one value per way of putting the working tree back.
///
/// Magit's fourth value, `nil` ("keep nothing", a `reset --hard`), has no
/// row here: the two commands that pass it - `z` both and `x` keeping
/// index - run `git stash push`, which does that cleanup itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Keep {
    /// `'index`: `git checkout -- .`, so the worktree goes back to what
    /// is staged and the index is left alone.
    Index,
    /// `'worktree`: the staged diff reversed out of index *and*
    /// worktree, leaving unstaged work where it is.
    Worktree,
    /// `t`: nothing at all. The snapshot rows, which record a stash and
    /// change nothing.
    Everything,
}

/// `magit-stash-save`, minus the two rows that reach `git stash push`.
///
/// The order is the load-bearing part and it is magit's: **store first,
/// clean up second**. Reversed, the cleanup would throw away the very
/// changes the stash commit has not been written from yet.
fn save<S: StashOps + StatusOps + ?Sized>(
    service: &S,
    message: &str,
    index: bool,
    worktree: bool,
    untracked: Untracked,
    keep: Keep,
) -> Result<(), GitError> {
    let (_, untracked_files, unstaged, staged) = service.status()?;
    // `(if (or (and index (magit-staged-files t)) ...)` - each requested
    // side is asked about, and nothing being there is a refusal rather
    // than an empty stash.
    let anything = (index && !staged.is_empty())
        || (worktree && !unstaged.is_empty())
        || (untracked.any() && !untracked_files.is_empty());
    if !anything {
        // Magit's own wording, and its own choice of which side to name.
        let what = if !index {
            "unstaged"
        } else if !worktree {
            "staged"
        } else {
            "local"
        };
        return Err(GitError::Command(format!("No {what} changes to save")));
    }

    // Magit's own prompt default - `On <branch>: <sha> <subject>`, not
    // the `WIP on ...` git would have written for itself.
    let message = if message.is_empty() {
        format!("On {}", service.stash_summary()?)
    } else {
        message.to_string()
    };
    let rev = service.stash_create(&message, index, worktree, untracked)?;
    service.stash_store(&message, &rev)?;

    match keep {
        Keep::Everything => Ok(()),
        Keep::Worktree => service.discard_staged_changes(),
        Keep::Index => {
            service.checkout_worktree_from_index()?;
            if untracked.any() {
                service.clean_untracked(untracked.ignored())?;
            }
            Ok(())
        }
    }
}

/// The switches as magit's UNTRACKED: `-a` outranks `-u`, since `--all`
/// includes what `--include-untracked` would have taken.
fn untracked_from(switches: Switches) -> Untracked {
    if switches.all {
        Untracked::All
    } else if switches.include_untracked {
        Untracked::Tracked
    } else {
        Untracked::None
    }
}

/// `i`: stash the index alone. Unstaged and untracked changes stay put,
/// and the stashed changes come back out of both the index and the
/// worktree - which is why this can fail on a worktree that is not clean.
pub fn index<S: StashOps + StatusOps + ?Sized>(service: &S, message: &str) -> Result<(), GitError> {
    save(
        service,
        message,
        true,
        false,
        Untracked::None,
        Keep::Worktree,
    )
}

/// `w`: stash the unstaged half. What was staged stays staged.
pub fn worktree<S: StashOps + StatusOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    save(
        service,
        message,
        false,
        true,
        untracked_from(switches),
        Keep::Index,
    )
}

/// `Z`: record a stash of everything and change nothing - magit's
/// `magit-snapshot-both`, whose `keep` is `t`.
///
/// Not a push followed by an apply, which is what this used to be: `git
/// stash apply` without `--index` unstages everything it restores, so a
/// snapshot silently flattened the index/worktree split it exists to
/// preserve.
pub fn snapshot<S: StashOps + StatusOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    save(
        service,
        &snapshot_message(service, message)?,
        true,
        true,
        untracked_from(switches),
        Keep::Everything,
    )
}

/// `I`: a snapshot of the index alone.
pub fn snapshot_index<S: StashOps + StatusOps + ?Sized>(service: &S) -> Result<(), GitError> {
    save(
        service,
        &snapshot_message(service, "")?,
        true,
        false,
        Untracked::None,
        Keep::Everything,
    )
}

/// `W`: a snapshot of the unstaged half alone.
pub fn snapshot_worktree<S: StashOps + StatusOps + ?Sized>(
    service: &S,
    switches: Switches,
) -> Result<(), GitError> {
    save(
        service,
        &snapshot_message(service, "")?,
        false,
        true,
        untracked_from(switches),
        Keep::Everything,
    )
}

/// `magit-snapshot-save` builds its own message - `(concat "WIP on "
/// (magit-stash-summary))` - and its three rows read nothing from the user
/// at all, which is the other thing separating them from the Stash column.
///
/// wagit's `Z` row does have a message step, since it had one before this;
/// anything typed there wins, and an empty answer lands on magit's string.
fn snapshot_message<S: StashOps + ?Sized>(service: &S, typed: &str) -> Result<String, GitError> {
    if !typed.is_empty() {
        return Ok(typed.to_string());
    }
    Ok(format!("WIP on {}", service.stash_summary()?))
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

#[cfg(test)]
mod tests {
    use super::index_of;

    /// The shapes `magit-branch-and-checkout`'s `"^stash@{[0-9]+}$"`
    /// accepts, and the index each names.
    #[test]
    fn a_well_formed_stash_ref_yields_its_index() {
        assert_eq!(index_of("stash@{0}"), Some(0));
        assert_eq!(index_of("stash@{7}"), Some(7));
        assert_eq!(index_of("stash@{12}"), Some(12));
        // Renormalised in the argv, as magit's own regex would leave it
        // to git to read.
        assert_eq!(index_of("stash@{007}"), Some(7));
    }

    /// **Anchored at both ends**, which is the half a loose
    /// `strip_prefix` + `trim_end_matches('}')` gets wrong.
    ///
    /// `stash@{0}}` is the case that separates the two: every other
    /// reject here fails a loose parse as well, so without it the
    /// anchoring is untested - the catch `b c`'s own review recorded.
    #[test]
    fn anything_else_is_not_a_stash_ref() {
        for spec in [
            "stash",
            "stash@{}",
            "stash@{x}",
            "stash@{0}x",
            "xstash@{0}",
            "stash@{-1}",
            "stash@{0}}",
            "main",
            "",
        ] {
            assert_eq!(index_of(spec), None, "{spec:?} is not a stash ref");
        }
    }

    /// Where this stops being the regex: magit's matches an index no
    /// stash can have and hands it to git to complain about, and the
    /// `u32` parse refuses it here. The two differ only in which error
    /// text you get.
    #[test]
    fn an_index_too_large_for_a_u32_is_refused_rather_than_passed_on() {
        assert_eq!(index_of("stash@{4294967296}"), None);
    }
}
