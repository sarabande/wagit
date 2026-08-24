//! The 3 push-transient actions: push to the branch's configured
//! `@{push}` target, set upstream, or push to a typed remote/refspec. Kept
//! independent of `App`/ratatui, same rationale as `commit`.

use crate::GitError;
use crate::service::{PushOptions, PushTarget, SyncOps, TagOps};

#[derive(Default, Clone, Copy)]
pub struct Switches {
    pub force_with_lease: bool,
    pub no_verify: bool,
    pub tags: bool,
    pub follow_tags: bool,
}

fn push_with<S: SyncOps + ?Sized>(
    service: &S,
    switches: Switches,
    target: PushTarget,
) -> Result<(), GitError> {
    service.push(&PushOptions {
        force_with_lease: switches.force_with_lease,
        no_verify: switches.no_verify,
        tags: switches.tags,
        follow_tags: switches.follow_tags,
        target,
    })
}

/// `p`: push to the current branch's `@{push}` target.
pub fn push<S: SyncOps + ?Sized>(service: &S, switches: Switches) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::Configured)
}

/// `u`: no upstream configured yet - set it to `origin/<branch>` and push.
pub fn set_upstream<S: SyncOps + ?Sized>(service: &S, switches: Switches) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::SetUpstream)
}

/// `e`: push to a remote/refspec the user typed, e.g. "origin my-branch".
pub fn push_to<S: SyncOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::Explicit(target))
}

/// `t`: every tag, to a remote the user picked. Magit's `magit-push-tags`.
/// The switches ride along, so `-f` forces the tag push too.
pub fn push_tags<S: SyncOps + ?Sized>(
    service: &S,
    remote: &str,
    switches: Switches,
) -> Result<(), GitError> {
    push_with(
        service,
        Switches {
            tags: true,
            ..switches
        },
        PushTarget::Explicit(remote),
    )
}

/// `T`: one tag, to one remote. Magit's `magit-push-tag`, which reads the
/// tag and then where to send it - two prompts, which is why this row
/// stayed dimmed until the transient engine could ask twice.
pub fn push_tag<S: SyncOps + ?Sized>(
    service: &S,
    tag: &str,
    remote: &str,
    switches: Switches,
) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::Tag { tag, remote })
}

/// The tag step's candidates. Falls back to an empty list on failure, like
/// `branch::checkout_candidates` - the step still takes typed text.
pub fn tag_candidates<S: TagOps + ?Sized>(service: &S) -> Vec<String> {
    service.list_tags().unwrap_or_default()
}
