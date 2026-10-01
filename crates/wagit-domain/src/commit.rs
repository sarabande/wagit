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
pub struct Switches<'a> {
    pub all: bool,
    pub allow_empty: bool,
    pub no_verify: bool,
    pub reset_author: bool,
    /// `-A --author=`. Borrowed from the popup's own `Options`, which
    /// outlives the row that reads it.
    pub author: Option<&'a str>,
    /// `-C --reuse-message=`.
    pub reuse_message: Option<&'a str>,
}

/// The five switches that go straight through, as the base of every row's
/// `CommitOptions`. Magit hands `magit-commit-arguments` to every row and
/// `magit-commit-assert` validates rather than filters - it returns `args`
/// untouched and never removes one - so narrowing here is what made a
/// switch show as on and not reach the command.
///
/// Illegal *combinations* stay git's to refuse, as they are for magit,
/// which declares no `:incompatible` on this prefix. Measured against git
/// 2.55: `--only` with `--all`, `--reset-author` without `--amend`,
/// `--author` with `--reset-author`, and `-C` with `--fixup` are each
/// rejected - and each is reachable in magit too.
fn options(switches: Switches<'_>) -> CommitOptions<'_> {
    CommitOptions {
        all: switches.all,
        allow_empty: switches.allow_empty,
        no_verify: switches.no_verify,
        reset_author: switches.reset_author,
        author: switches.author,
        reuse_message: switches.reuse_message,
        ..Default::default()
    }
}

/// wagit's own message, unless `--reuse-message=` displaces it.
///
/// This conflict is **wagit's, not magit's**: magit's rows open an editor,
/// so `-C` merely pre-fills it and you accept what it holds. wagit reads
/// the message itself and passes `-m`, which git refuses beside `-C`
/// (measured). Deferring to `-C` is the same choice `commit` already
/// documents - accepting the message `-C` carries is what accepting
/// magit's pre-filled editor amounts to.
fn message_beside<'a>(switches: Switches<'_>, message: &'a str) -> Option<&'a str> {
    switches.reuse_message.map_or(Some(message), |_| None)
}

/// Create column: message input, no target needed.
pub fn commit<S: CommitOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        message: message_beside(switches, message),
        ..options(switches)
    })
}

/// Edit HEAD column: amend staged changes into HEAD without editing its message.
pub fn extend<S: CommitOps + ?Sized>(service: &S, switches: Switches) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        amend: true,
        // Unconditional, as magit's own `magit-commit-extend` passes it -
        // `"commit" "--amend" "--no-edit" args`, with `args` free to carry
        // `--reuse-message=`. Checked against git rather than assumed:
        // `--amend --no-edit --reuse-message=X` is accepted and takes X's
        // message, where a message of *ours* (`-m`/`-F`) would be refused.
        // A first cut made this conditional, which magit has no equivalent
        // of.
        no_edit: true,
        ..options(switches)
    })
}

/// Edit HEAD column: reword HEAD's message without changing its tree.
pub fn amend<S: CommitOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        message: message_beside(switches, message),
        amend: true,
        ..options(switches)
    })
}

pub fn reword<S: CommitOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        message: message_beside(switches, message),
        amend: true,
        only: true,
        // `cl-pushnew "--allow-empty"` in `magit-commit-reword`: forced on
        // whether or not the switch is, since rewording touches no tree.
        allow_empty: true,
        ..options(switches)
    })
}

/// Edit column: create a fixup!/squash! commit targeting `target`, message untouched.
pub fn fixup<S: CommitOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        fixup: Some(target),
        ..options(switches)
    })
}

pub fn squash<S: CommitOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        squash: Some(target),
        ..options(switches)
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
/// **Carries `no_verify` and nothing else, deliberately.** This second
/// commit is wagit's own machinery, not a magit command: magit's
/// `alter`/`augment`/`revise` are a *single* invocation whose editor
/// authors the message, and the switches went to that one. Re-applying
/// `--all` here would stage whatever appeared since, and `--author`/
/// `--reset-author` would re-attribute a commit the first call already
/// attributed. Hooks stay disabled because both halves are one action.
fn amend_preserving_autosquash_prefix<S: StatusOps + CommitOps + ?Sized>(
    service: &S,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    // With `-C` set there is no message of wagit's to inject: the first
    // commit already carries the one `--reuse-message=` supplied, which is
    // exactly what magit's editor would have opened holding and the user
    // accepted. Amending here would replace it wholesale - the switch
    // reaching the command and then having no effect, which is the class
    // of bug this row is being fixed for.
    if switches.reuse_message.is_some() {
        return Ok(());
    }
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
        no_verify: switches.no_verify,
        ..Default::default()
    })
}

/// Edit column: create a fixup! commit that also replaces target's message.
pub fn alter<S: CommitOps + StatusOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        fixup: Some(&format!("amend:{target}")),
        ..options(switches)
    })?;
    amend_preserving_autosquash_prefix(service, switches, message)
}

/// Edit column: create a squash! commit, authoring `message` as its own
/// message now. Unlike `alter`, git's own squash semantics concatenate
/// the target's original message with this one when folded (real magit's
/// Squash-vs-Fixup distinction) - that's expected, not a bug.
pub fn augment<S: CommitOps + StatusOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        squash: Some(target),
        ..options(switches)
    })?;
    amend_preserving_autosquash_prefix(service, switches, message)
}

/// Edit column: reword target's message via a fixup! commit, without touching its tree.
pub fn revise<S: CommitOps + StatusOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        fixup: Some(&format!("reword:{target}")),
        ..options(switches)
    })?;
    amend_preserving_autosquash_prefix(service, switches, message)
}

/// Edit-and-rebase column: fixup `target` and immediately fold it in.
pub fn instant_fixup<S: CommitOps + RebaseOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        fixup: Some(target),
        ..options(switches)
    })?;
    service.rebase_autosquash(target)
}

/// Edit-and-rebase column: squash into `target` with `message`, then immediately fold it in.
/// Same squash-concatenates-messages caveat as `augment` applies here.
pub fn instant_squash<S: CommitOps + StatusOps + RebaseOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
    message: &str,
) -> Result<(), GitError> {
    service.commit(&CommitOptions {
        no_edit: true,
        squash: Some(target),
        ..options(switches)
    })?;
    amend_preserving_autosquash_prefix(service, switches, message)?;
    service.rebase_autosquash(target)
}
