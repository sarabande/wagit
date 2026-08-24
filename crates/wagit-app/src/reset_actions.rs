//! The reset transient's tables, from `magit-reset`'s own layout.
//!
//! Magit confirms none of these - `--hard` included. It bolds the word
//! "Hard" in the prompt and leaves it at that, so the wording here carries
//! the warning rather than a `PendingAction` magit has no equivalent of.
//!
//! One row stays dimmed for a real reason rather than for lack of effort:
//! `w` worktree is not a reset at all in magit - it builds a temporary
//! index at the target and runs `checkout-index --all --force` through it.
//! `f` file is a checkout too (`magit-file-checkout`, `git checkout <rev>
//! -- <file>`), but that one needed no such machinery - it landed as a
//! two-step row, revision then file, the file step's candidates read from
//! the revision the first step just answered.
//!
//! `b` branch is magit's `magit-branch-reset`, which is also the branch
//! popup's `x` - so the row itself lives in `branch_actions` and this table
//! points at it. Its context is the checked-out branch, since resetting the
//! branch you are standing on has to move the worktree with it.

use crate::branch_actions::{Current, RESET_STEPS, branch_step};
use crate::transient::{Command, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::branch::checkout_candidates;
use wagit_domain::reset;
use wagit_domain::service::prelude::*;

pub const SWITCHES: &[Switch] = &[];

fn always(_ctx: &Current) -> bool {
    true
}
fn never(_ctx: &Current) -> bool {
    false
}

fn submit_mixed(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    reset::mixed(service, target)
}
fn submit_soft(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    reset::soft(service, target)
}
fn submit_hard(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    reset::hard(service, target)
}
fn submit_keep(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    reset::keep(service, target)
}
fn submit_index(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    reset::index(service, target)
}

/// A row Magit has that wagit can't run yet, listed in place and dimmed.
fn unavailable(_service: &dyn GitService, _ctx: &Current, _opts: &Options) -> Result<(), GitError> {
    Ok(())
}

/// `f`'s second step: candidates come from the revision the *first* step
/// just answered, the same "later step narrows on an earlier one" shape
/// magit's worktree-directory prefill already uses elsewhere in this
/// engine. Falls back to an empty list on error rather than propagating -
/// `Step::items` has no `Result` in its signature, and an empty list still
/// accepts arbitrary typed text.
fn revision_file_step(service: &dyn GitService, answers: &[String]) -> Vec<String> {
    let Some(rev) = answers.first() else {
        return Vec::new();
    };
    service.revision_files(rev).unwrap_or_default()
}

/// `f`: revision then file, in that order - `magit-file-checkout`'s own
/// `interactive` spec reads them the same way.
const FILE_CHECKOUT_STEPS: &[Step<dyn GitService>] = &[
    Step {
        prompt: "Checkout from revision (enter to confirm, esc to cancel):",
        items: Some(branch_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
    Step {
        prompt: "Checkout file (enter to confirm, esc to cancel):",
        items: Some(revision_file_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
];

fn submit_file_checkout(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [rev, file] = answers else {
        return Ok(());
    };
    wagit_domain::reset::checkout_file(service, rev, file)
}

macro_rules! placeholder {
    ($key:expr, $group:expr, $help:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: never,
            command: Command::Immediate(unavailable),
        }
    };
}

macro_rules! reset_row {
    ($key:expr, $help:expr, $prompt:expr, $submit:expr) => {
        TransientAction {
            key: $key,
            group: "Reset this",
            help: $help,
            available: always,
            enabled: |_| true,
            command: Command::NeedsSelection {
                prompt: $prompt,
                items: checkout_candidates,
                on_submit: $submit,
            },
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Current, GitError>] = &[
    TransientAction {
        key: "b",
        group: "Reset",
        help: "branch",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: RESET_STEPS,
            on_submit: crate::branch_actions::submit_reset,
        },
    },
    TransientAction {
        key: "f",
        group: "Reset",
        help: "file",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: FILE_CHECKOUT_STEPS,
            on_submit: submit_file_checkout,
        },
    },
    reset_row!(
        "m",
        "mixed    (HEAD and index)",
        "Reset HEAD and index to (enter to confirm, esc to cancel):",
        submit_mixed
    ),
    reset_row!(
        "s",
        "soft     (HEAD only)",
        "Soft reset HEAD to (enter to confirm, esc to cancel):",
        submit_soft
    ),
    reset_row!(
        "h",
        "hard     (HEAD, index and worktree)",
        "HARD reset, discarding uncommitted work - reset everything to (enter to confirm, esc to cancel):",
        submit_hard
    ),
    reset_row!(
        "k",
        "keep     (HEAD and index, keeping uncommitted)",
        "Reset HEAD and index to, keeping uncommitted changes (enter to confirm, esc to cancel):",
        submit_keep
    ),
    reset_row!(
        "i",
        "index    (only)",
        "Reset the index to (enter to confirm, esc to cancel):",
        submit_index
    ),
    placeholder!("w", "Reset this", "worktree (only)"),
];

/// `x`, `magit-reset-quickly` - the same `git reset --mixed` this table's
/// own `m` row runs, reached without the popup. Its own second half (a
/// prefix argument switching to `--hard`) has no equivalent here - wagit
/// has no numeric-prefix-argument input at all, and `X h` already reaches
/// a hard reset directly, so this covers exactly the command's default
/// behaviour rather than an approximation of its prefix-argument one.
/// Shares `branch_actions::branch_step` for its candidates rather than a
/// second identical wrapper - unlike the cycling-algorithm duplication
/// this repo keeps deliberately separate elsewhere (different write
/// targets), this one varies by nothing at all.
pub(crate) const QUICK_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Reset HEAD and index to (enter to confirm, esc to cancel):",
    items: Some(branch_step),
    initial: None,
    prompt_for: None,
    answered_by: None,
    choices: None,
}];
