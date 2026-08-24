//! Assembles a `GitService`'s separate status/log/stash calls into one
//! `RepoSnapshot`, mirroring the Python `git/snapshot.py::build_snapshot`
//! this was originally ported from.

use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::RepoSnapshot;

/// Whether the commits section is showing *unpushed* commits rather than
/// plain recent ones.
///
/// Magit's `magit-insert-unpushed-to-upstream-or-recent` branches on exactly
/// this ("no upstream, or HEAD is an ancestor of it" -> recent), and so does
/// the label on `magit-status-jump`'s `pu` row. One predicate for both, so
/// the row can't come to disagree with the heading it points at.
pub fn shows_unpushed(branch: &wagit_domain::types::Branch) -> bool {
    branch.upstream.is_some() && branch.ahead > 0
}

/// Whether the two `<push-remote>` sections are inserted at all.
///
/// Magit's `magit--insert-pushremote-log-p`: there must *be* a push branch,
/// and it must not be the same ref as the upstream. When they coincide the
/// upstream sections already say everything the push-remote ones would, and
/// magit suppresses the duplicates rather than listing each commit twice.
/// (Its full condition also asks whether the unpulled-from-upstream
/// inserter is in the sections hook; it is, by default, so the test reduces
/// to this.)
pub fn shows_push_remote(branch: &wagit_domain::types::Branch) -> bool {
    branch.push_remote.is_some() && branch.push_remote != branch.upstream
}

/// `magit-log-section-commit-count`, which decides how many commits the
/// status buffer's commit section lists. Magit ships 10; the Doom
/// configuration wagit is calibrated against sets 100.
pub const STATUS_COMMIT_COUNT: usize = 100;

pub fn build_snapshot(service: &dyn GitService) -> Result<RepoSnapshot, GitError> {
    let (branch, untracked, unstaged, staged) = service.status()?;

    let (recent_commits, recent_commits_heading) = if shows_unpushed(&branch) {
        let commits = service.unpushed_commits()?;
        // Matches Magit's real heading exactly, e.g. "Unmerged into
        // origin/main (1)" - a count in parens like every other section,
        // not the period this used to end with.
        let heading = format!(
            "Unmerged into {} ({})",
            branch.upstream.as_ref().expect("checked above"),
            commits.len()
        );
        (commits, heading)
    } else {
        (
            service.recent_commits(STATUS_COMMIT_COUNT)?,
            "Recent commits".to_string(),
        )
    };

    // Asked only when magit would insert the section: a push-remote read
    // that coincides with the upstream is one magit never performs.
    let (unpushed_to_push_remote, unpulled_from_push_remote) = if shows_push_remote(&branch) {
        (
            service.unpushed_to_push_remote()?,
            service.unpulled_from_push_remote()?,
        )
    } else {
        (Vec::new(), Vec::new())
    };
    // Unlike the unpushed side, this needs no "or recent" fallback: with no
    // upstream there is nothing to be behind, and `unpulled_commits`
    // answers empty.
    let unpulled_from_upstream = service.unpulled_commits()?;

    let stashes = service.list_stashes()?;

    let merging = service.merge_state()?;
    Ok(RepoSnapshot {
        unpushed_to_push_remote,
        unpulled_from_push_remote,
        unpulled_from_upstream,
        branch,
        merging,
        untracked,
        unstaged,
        staged,
        recent_commits,
        stashes,
        recent_commits_heading,
    })
}
