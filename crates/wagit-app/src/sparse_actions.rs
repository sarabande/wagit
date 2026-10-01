//! `>`, magit's `magit-sparse-checkout`.
//!
//! Predicate-split over one piece of state, the same shape `B` (bisect),
//! `w` (`magit-am`) and `A`/`V` (sequencer) already have: magit wraps one
//! half in `:if-not magit-sparse-checkout-enabled-p` and the other in
//! `:if`, so enabling and managing a sparse checkout are never offered
//! together. `Ctx` is that predicate, resolved when the popup opens.
//!
//! Two things the dumped layout flattens, and which the `.el` source
//! carries instead. First, the `[Arguments for enabling]` group sits
//! inside the `:if-not` half, so the switch list vanishes entirely once a
//! sparse checkout exists - `switches(enabled)` returning `&[]` is
//! `bisect_actions`' own precedent. Second, `s`/`a` are *unconditional*:
//! they sit in a third subgroup with no predicate at all, because each
//! runs `magit-sparse-checkout--auto-enable` first and so works from
//! either state.
//!
//! `>` is bound in `magit-mode-map` (`magit-mode.el:421`), not
//! `magit-status-mode-map`, so it opens in every buffer - unlike `M-1`-`M-4`,
//! which are correctly gated to the status buffer.

use crate::transient::{Command, Match, Step, Switch, TransientAction};
use wagit_domain::GitError;
// `GitService` alone, not `service::prelude::*`: a supertrait method
// resolves through a trait object's vtable without its declaring trait
// being in scope, so naming `SparseCheckoutOps` here is an unused import -
// checked, not assumed. The blanket prelude import elsewhere is a recorded
// imprecision to fix when touching a file, not one to propagate into new ones.
use wagit_domain::service::GitService;
use wagit_domain::sparse;

/// `magit-sparse-checkout-enabled-p` - whether `core.sparseCheckout` is on.
pub type Ctx = bool;

/// Magit's `[Arguments for enabling]` group carries `:if-not
/// magit-sparse-checkout-enabled-p`, so it is absent once a sparse
/// checkout exists - the switch belongs to `e`, and there is nothing left
/// to enable. `Switch` carries no availability predicate of its own, so
/// this resolves at open time exactly as the popup's action groups do.
pub fn switches(enabled: bool) -> &'static [Switch] {
    if enabled { &[] } else { SWITCHES }
}

/// `-i` is dim, and for a *measured* reason rather than a structural one:
/// `git sparse-checkout init --cone --sparse-index` writes an index gix
/// cannot diff, and wagit - which reads every working-tree fact through
/// that diff - then refuses to open the repository at all, recoverable
/// only from outside wagit. That refusal is the one issue #8 shipped;
/// this switch is how a user would otherwise walk into it. Dim **until
/// gix supports the sparse index**, not permanently, unlike `-x
/// --no-ext-diff` (meaningless here) or `-e` (needs an editor wagit
/// cannot host).
pub const SWITCHES: &[Switch] = &[Switch {
    key: "-i",
    label: "Use sparse index (--sparse-index)",
    enabled: false,
    group: "Arguments for enabling",
}];

fn disabled(enabled: &Ctx) -> bool {
    !*enabled
}
fn is_enabled(enabled: &Ctx) -> bool {
    *enabled
}
fn always(_ctx: &Ctx) -> bool {
    true
}

/// One free-text line, split on commas the way
/// `completing-read-multiple` splits its own input.
///
/// A picker would be the divergence here, not the shortcut: magit reads
/// *several* directories at once, and `Step::items` selects one, which
/// would silently turn `set` into "one directory at a time". Free text is
/// also what the established precedent asks for - `--sort=`,
/// `magit-init`'s directory, `magit-clone`'s `[p]` answer,
/// `magit-subtree`'s `--prefix=`, `magit-am`'s patch file. The
/// "`i s` is dim because wagit's pickers enumerate refs, not paths"
/// precedent does not transfer: that row reads through
/// `read-directory-name`, a filesystem browser, which is a different
/// thing from a completing-read over a list git computes.
///
/// "separated by commas" is wagit's own addition to magit's wording. Its
/// minibuffer reveals the separator through the completion UI; wagit's
/// line editor has none, so without it the convention is unguessable.
const fn directories_step<C>(prompt: &'static str) -> Step<dyn GitService, C> {
    Step {
        require_match: Match::Free,
        prompt,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
        items: None,
        initial: None,
    }
}

const SET_STEPS: &[Step<dyn GitService, Ctx>] = &[directories_step(
    "Include these directories, separated by commas",
)];
const ADD_STEPS: &[Step<dyn GitService, Ctx>] = &[directories_step(
    "Add these directories, separated by commas",
)];

/// An answer of nothing at all runs no command, as an abandoned magit
/// prompt does.
fn typed(answers: &[String]) -> Vec<String> {
    answers
        .first()
        .map(|line| sparse::split_directories(line))
        .unwrap_or_default()
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "e",
        group: "Actions",
        help: "Enable sparse checkout",
        available: disabled,
        enabled: always,
        // `-i` never reaches here: it is dim, so `options` cannot hold it.
        command: Command::Immediate(|service, _ctx, _opts| service.sparse_checkout_init()),
    },
    TransientAction {
        key: "d",
        group: "Actions",
        help: "Disable sparse checkout",
        available: is_enabled,
        enabled: always,
        command: Command::Immediate(|service, _ctx, _opts| service.sparse_checkout_disable()),
    },
    TransientAction {
        key: "r",
        group: "Actions",
        help: "Reapply rules",
        available: is_enabled,
        enabled: always,
        command: Command::Immediate(|service, _ctx, _opts| service.sparse_checkout_reapply()),
    },
    TransientAction {
        key: "s",
        group: "Actions",
        help: "Set directories",
        available: always,
        enabled: always,
        command: Command::Steps {
            steps: SET_STEPS,
            on_submit: |service, _ctx, _opts, answers| {
                let directories = typed(answers);
                if directories.is_empty() {
                    return Ok(());
                }
                sparse::set_directories(service, &directories)
            },
        },
    },
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Add directories",
        available: always,
        enabled: always,
        command: Command::Steps {
            steps: ADD_STEPS,
            on_submit: |service, _ctx, _opts, answers| {
                let directories = typed(answers);
                if directories.is_empty() {
                    return Ok(());
                }
                sparse::add_directories(service, &directories)
            },
        },
    },
];
