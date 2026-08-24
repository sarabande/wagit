//! The 11 commit-transient actions, ported from Python's
//! `core/dispatch.py`. Kept independent of `App`/ratatui - each is a pure
//! function of (service, target, switches, message) so the git-command
//! orchestration (particularly the three two-step "edit and rebase"
//! actions) can be tested without any UI machinery.

use crate::GitError;
use crate::service::{CommitOps, CommitOptions, RebaseOps, StatusOps};

/// The four switches real magit binds to `-a`/`-e`/`-n`/`-R` chords; wagit
/// binds them to plain digit keys instead (see the Python `CommitPopup`'s
/// own doc comment for why).
#[derive(Default, Clone, Copy)]
pub struct Switches {
    pub all: bool,
    pub allow_empty: bool,
    pub no_verify: bool,
    pub reset_author: bool,
}

/// Create column: message input, no target needed.
pub fn commit<S: CommitOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        message: Some(message),
        all: switches.all,
        allow_empty: switches.allow_empty,
        no_verify: switches.no_verify,
        reset_author: switches.reset_author,
        ..Default::default()
    })
}

/// Edit HEAD column: amend staged changes into HEAD without editing its message.
pub fn extend<S: CommitOps + ?Sized>(service: &S, switches: Switches) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        amend: true,
        no_edit: true,
        no_verify: switches.no_verify,
        all: switches.all,
        allow_empty: switches.allow_empty,
        reset_author: switches.reset_author,
        ..Default::default()
    })
}

/// Edit HEAD column: reword HEAD's message without changing its tree.
pub fn amend<S: CommitOps + ?Sized>(
    service: &S,
    no_verify: bool,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        message: Some(message),
        amend: true,
        no_verify,
        ..Default::default()
    })
}

pub fn reword<S: CommitOps + ?Sized>(
    service: &S,
    no_verify: bool,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        message: Some(message),
        amend: true,
        only: true,
        allow_empty: true,
        no_verify,
        ..Default::default()
    })
}

/// Edit column: create a fixup!/squash! commit targeting `target`, message untouched.
pub fn fixup<S: CommitOps + ?Sized>(
    service: &S,
    target: &str,
    no_verify: bool,
    all: bool,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        fixup: Some(target),
        no_verify,
        all,
        ..Default::default()
    })
}

pub fn squash<S: CommitOps + ?Sized>(
    service: &S,
    target: &str,
    no_verify: bool,
    all: bool,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        squash: Some(target),
        no_verify,
        all,
        ..Default::default()
    })
}

/// `--fixup=amend:`/`reword:` and plain `--squash=` all generate a
/// "amend! <subject>" / "squash! <subject>" first line that
/// `rebase --autosquash` requires verbatim to recognize and fold the
/// commit later - amending the message wholesale (as a first attempt at
/// this did) silently destroys that line, so autosquash just leaves the
/// commit sitting there unfolded. Reading HEAD's own just-generated
/// subject back and keeping it as the first line, with the real message
/// after a blank line, preserves it regardless of exactly which prefix
/// word git used.
fn amend_preserving_autosquash_prefix<S: StatusOps + CommitOps + ?Sized>(
    service: &S,
    no_verify: bool,
    message: &str,
) -> Result<(), GitError> {
    let prefix = service
        .recent_commits(1)?
        .into_iter()
        .next()
        .map(|c| c.summary)
        .unwrap_or_default();
    let full_message = format!("{prefix}\n\n{message}");
    // `allow_empty` unconditionally: `revise`'s reword-only fixup commit
    // carries no diff, and amending it without this fails outright
    // ("would make it empty"). Harmless for alter/augment/instant_squash,
    // whose commits already carry a real diff.
    service.commit(&CommitOptions {
        message: Some(&full_message),
        amend: true,
        allow_empty: true,
        no_verify,
        ..Default::default()
    })
}

/// Edit column: create a fixup! commit that also replaces target's message.
pub fn alter<S: CommitOps + StatusOps + ?Sized>(
    service: &S,
    target: &str,
    no_verify: bool,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        fixup: Some(&format!("amend:{target}")),
        no_verify,
        ..Default::default()
    })?;
    amend_preserving_autosquash_prefix(service, no_verify, message)
}

/// Edit column: create a squash! commit, authoring `message` as its own
/// message now. Unlike `alter`, git's own squash semantics concatenate
/// the target's original message with this one when folded (real magit's
/// Squash-vs-Fixup distinction) - that's expected, not a bug.
pub fn augment<S: CommitOps + StatusOps + ?Sized>(
    service: &S,
    target: &str,
    no_verify: bool,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        squash: Some(target),
        no_verify,
        ..Default::default()
    })?;
    amend_preserving_autosquash_prefix(service, no_verify, message)
}

/// Edit column: reword target's message via a fixup! commit, without touching its tree.
pub fn revise<S: CommitOps + StatusOps + ?Sized>(
    service: &S,
    target: &str,
    no_verify: bool,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        fixup: Some(&format!("reword:{target}")),
        no_verify,
        ..Default::default()
    })?;
    amend_preserving_autosquash_prefix(service, no_verify, message)
}

/// Edit-and-rebase column: fixup `target` and immediately fold it in.
pub fn instant_fixup<S: CommitOps + RebaseOps + ?Sized>(
    service: &S,
    target: &str,
    no_verify: bool,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        fixup: Some(target),
        no_verify,
        ..Default::default()
    })?;
    service.rebase_autosquash(target)
}

/// Edit-and-rebase column: squash into `target` with `message`, then immediately fold it in.
/// Same squash-concatenates-messages caveat as `augment` applies here.
pub fn instant_squash<S: CommitOps + StatusOps + RebaseOps + ?Sized>(
    service: &S,
    target: &str,
    no_verify: bool,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        squash: Some(target),
        no_verify,
        ..Default::default()
    })?;
    amend_preserving_autosquash_prefix(service, no_verify, message)?;
    service.rebase_autosquash(target)
}
