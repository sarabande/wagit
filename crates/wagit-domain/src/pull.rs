//! The pull transient's actions.
//!
//! `--ff-only` and `--rebase` are mutually exclusive as far as git is
//! concerned, but magit lets both switches be toggled and leaves git to
//! complain - so this passes both through rather than silently dropping
//! one, keeping the failure git's to report (which wagit surfaces as an
//! error popup rather than a crash).

use crate::GitError;
use crate::service::{PullOptions, PullTarget, SyncOps};

#[derive(Default, Clone, Copy)]
pub struct Switches {
    pub ff_only: bool,
    pub rebase: bool,
    pub force: bool,
}

fn pull_with<S: SyncOps + ?Sized>(
    service: &S,
    switches: Switches,
    target: PullTarget,
) -> Result<(), GitError> {
    service.pull(&PullOptions {
        ff_only: switches.ff_only,
        rebase: switches.rebase,
        force: switches.force,
        target,
    })
}

/// `p`: pull from the branch's push-remote.
pub fn pull_from_pushremote<S: SyncOps + ?Sized>(
    service: &S,
    switches: Switches,
) -> Result<(), GitError> {
    pull_with(service, switches, PullTarget::PushRemote)
}

/// `u`: pull from the branch's upstream.
pub fn pull_from_upstream<S: SyncOps + ?Sized>(
    service: &S,
    switches: Switches,
) -> Result<(), GitError> {
    pull_with(service, switches, PullTarget::Upstream)
}

/// `e`: pull from a remote/branch the user typed.
pub fn pull_from<S: SyncOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    pull_with(service, switches, PullTarget::Explicit(target))
}
