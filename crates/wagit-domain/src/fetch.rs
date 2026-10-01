//! The fetch transient's actions. Kept independent of `App`/ratatui, same
//! rationale as `commit` and `push`.
//!
//! Magit's fetch popup at default verbosity offers four targets and three
//! switches; `--unshallow` is level 7, so it stays hidden the same way the
//! branch popup's hidden rows do.

use crate::GitError;
use crate::service::{FetchOptions, FetchTarget, SyncOps};

#[derive(Default, Clone, Copy)]
pub struct Switches {
    pub prune: bool,
    pub tags: bool,
    pub force: bool,
}

fn fetch_with<S: SyncOps + ?Sized>(
    service: &S,
    switches: Switches,
    target: FetchTarget,
) -> Result<(), GitError> {
    service.fetch(&FetchOptions {
        prune: switches.prune,
        tags: switches.tags,
        force: switches.force,
        target,
    })
}

/// `p`: fetch from the branch's push-remote.
pub fn fetch_from_pushremote<S: SyncOps + ?Sized>(
    service: &S,
    switches: Switches,
) -> Result<(), GitError> {
    fetch_with(service, switches, FetchTarget::PushRemote)
}

/// `u`: fetch from the branch's upstream.
pub fn fetch_from_upstream<S: SyncOps + ?Sized>(
    service: &S,
    switches: Switches,
) -> Result<(), GitError> {
    fetch_with(service, switches, FetchTarget::Upstream)
}

/// `e`: fetch from a remote the user typed.
pub fn fetch_other<S: SyncOps + ?Sized>(
    service: &S,
    remote: &str,
    switches: Switches,
) -> Result<(), GitError> {
    fetch_with(service, switches, FetchTarget::Explicit(remote))
}

/// `o`/`r`: one ref from a remote the user named. Magit has two commands
/// here - `magit-fetch-branch` and `magit-fetch-refspec` - but one
/// `magit-git-fetch` call between them: what differs is the reader (a
/// branch name relative to the remote, against a whole refspec completed
/// over `git ls-remote`), which is the popup's business, not the use
/// case's.
pub fn fetch_ref<S: SyncOps + ?Sized>(
    service: &S,
    remote: &str,
    refspec: &str,
    switches: Switches,
) -> Result<(), GitError> {
    fetch_with(service, switches, FetchTarget::Ref { remote, refspec })
}

/// `a`: fetch from every remote.
pub fn fetch_all<S: SyncOps + ?Sized>(service: &S, switches: Switches) -> Result<(), GitError> {
    fetch_with(service, switches, FetchTarget::AllRemotes)
}
