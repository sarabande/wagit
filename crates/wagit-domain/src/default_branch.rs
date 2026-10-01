//! `magit-update-default-branch` - the command behind the remote popup's
//! `d u` and the branch popup's `B`, which are two rows over one thing.
//!
//! It exists for the day an upstream renames its default branch: it asks
//! the remote what the branch is called now, renames the local branch that
//! tracked the old name, and rewrites every upstream that pointed at it.

use crate::GitError;
use crate::service::{BranchOps, ConfigOps, RemoteOps, SyncOps};

/// The remote names magit tries in order when `magit.primaryRemote` names
/// none that exists - `magit-primary-remote-names`.
///
/// **`upstream` comes first**, which is the opposite of
/// [`RemoteOps::current_remote`]'s preference for `origin`: this is
/// "the repository others are forked from", where that one is "the remote
/// this branch pushes to". Two different questions, deliberately ordered
/// differently, and easy to conflate.
const PRIMARY_REMOTE_NAMES: &[&str] = &["upstream", "origin"];

/// `magit-primary-remote`. `None` when neither a configured
/// `magit.primaryRemote` nor any of the conventional names exists - magit
/// makes no "just take the first remote" fallback here, unlike
/// `magit-get-some-remote`.
pub fn primary_remote<S: ConfigOps + RemoteOps + ?Sized>(service: &S) -> Option<String> {
    let remotes = service.list_remotes().ok()?;
    let configured = service.config_string("magit.primaryRemote");
    configured
        .into_iter()
        .chain(PRIMARY_REMOTE_NAMES.iter().map(|name| name.to_string()))
        .find(|candidate| remotes.contains(candidate))
}

/// `magit--get-default-branch`'s read half: the branch
/// `refs/remotes/<remote>/HEAD` currently names.
pub fn current<S: RemoteOps + ?Sized>(service: &S, remote: &str) -> Option<String> {
    service.remote_head(remote)
}

/// `magit--get-default-branch`'s *update* half: `git fetch --prune`, then
/// `git remote set-head --auto <remote>`, then read the ref again.
///
/// Both are network calls, and magit runs them inline for the same reason
/// wagit does - the answer is what the rest of the command branches on.
pub fn refresh<S: RemoteOps + SyncOps + ?Sized>(
    service: &S,
    remote: &str,
) -> Result<String, GitError> {
    // Magit's `(magit-git "fetch" "--prune")`, with no remote named -
    // `FetchTarget::Upstream` is the variant that adds no target argument,
    // so this is the bare `git fetch --prune` magit runs, not `--all`.
    service.fetch(&crate::service::FetchOptions {
        prune: true,
        tags: false,
        force: false,
        target: crate::service::FetchTarget::Upstream,
    })?;
    service.set_remote_head_auto(remote)?;
    current(service, remote)
        .ok_or_else(|| GitError::Refused("Cannot determine new default branch".to_string()))
}

/// `magit--set-default-branch`: rename the local branch if it is safe to,
/// then repoint every upstream that named the old default.
///
/// Two details are magit's and neither is guessable:
///
/// - the rename happens **only** when a local branch called `oldname`
///   exists *and* one called `newname` does not, so it never clobbers a
///   branch that is already there;
/// - what the surviving branches are repointed *to* depends on whether
///   `newname` is a local branch: if it is, upstreams become the local
///   branch, otherwise `<remote>/<newname>`.
pub fn set<S: BranchOps + ?Sized>(
    service: &S,
    remote: &str,
    newname: &str,
    oldname: &str,
) -> Result<(), GitError> {
    let mut branches = service.branch_upstreams()?;
    let has = |branches: &[(String, Option<String>)], name: &str| {
        branches.iter().any(|(branch, _)| branch == name)
    };

    if has(&branches, oldname) && !has(&branches, newname) {
        service.rename_branch(oldname, newname)?;
        // Magit rewrites its own copy of the list rather than re-reading,
        // so the upstream pass below sees the branch under its new name.
        for (branch, _) in branches.iter_mut() {
            if branch == oldname {
                *branch = newname.to_string();
            }
        }
    }

    let new_upstream = if has(&branches, newname) {
        newname.to_string()
    } else {
        format!("{remote}/{newname}")
    };
    let old_remote_ref = format!("{remote}/{oldname}");

    for (branch, upstream) in &branches {
        let Some(upstream) = upstream else { continue };
        if upstream == oldname {
            service.set_upstream(branch, Some(&new_upstream))?;
        } else if *upstream == old_remote_ref {
            service.set_upstream(branch, Some(&format!("{remote}/{newname}")))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::PRIMARY_REMOTE_NAMES;

    /// `upstream` before `origin`, which is the reverse of
    /// `current_remote`'s preference. Pinned because the two are easy to
    /// conflate and nothing else would notice a swap.
    #[test]
    fn the_primary_remote_names_prefer_upstream_over_origin() {
        assert_eq!(PRIMARY_REMOTE_NAMES, &["upstream", "origin"]);
    }
}
