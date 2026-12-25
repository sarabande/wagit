//! The reset transient's tables, from `magit-reset`'s own layout.
//!
//! Magit confirms none of these - `--hard` included. It bolds the word
//! "Hard" in the prompt and leaves it at that, so the wording here carries
//! the warning rather than a `PendingAction` magit has no equivalent of.
//!
//! **Every row runs.** Two of them are not resets: `w` worktree builds a
//! temporary index at the target and runs `checkout-index --all --force`
//! through it (`magit-with-temp-index`, the machinery that kept it dimmed
//! until `run_git_with_env` existed), and `f` file is `magit-file-checkout`
//! - `git checkout <rev> -- <file>` - which landed as a two-step row,
//!   revision then file, the file step's candidates read from the revision
//!   the first step just answered.
//!
//! `b` branch is magit's `magit-branch-reset`, which is also the branch
//! popup's `x` - so the row itself lives in `branch_actions` and this table
//! points at it. Its context is the checked-out branch, since resetting the
//! branch you are standing on has to move the worktree with it.

use crate::branch_actions::{Current, RESET_STEPS, branch_step};
use crate::transient::{Command, Match, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::branch::checkout_candidates;
use wagit_domain::reset;
use wagit_domain::service::prelude::*;

pub const SWITCHES: &[Switch] = &[];

fn always(_ctx: &Current) -> bool {
    true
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
/// `w`, `magit-reset-worktree`. Reached through the same
/// `magit-read-branch-or-commit` reader as its four neighbours, which is
/// what makes it a `reset_row!` despite running no `git reset` - see
/// `wagit_domain::reset::worktree`.
fn submit_worktree(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    reset::worktree(service, target)
}
fn submit_index(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    reset::index(service, target)
}

/// `f`'s second step: candidates come from the revision the *first* step
/// just answered, the same "later step narrows on an earlier one" shape
/// magit's worktree-directory prefill already uses elsewhere in this
/// engine. Falls back to an empty list on error rather than propagating -
/// `Step::items` has no `Result` in its signature, and an empty list still
/// accepts arbitrary typed text.
fn revision_file_step<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> Vec<String> {
    let Some(rev) = answers.first() else {
        return Vec::new();
    };
    service.revision_files(rev).unwrap_or_default()
}

/// `f`: revision then file, in that order - `magit-file-checkout`'s own
/// `interactive` spec reads them the same way.
const FILE_CHECKOUT_STEPS: &[Step<dyn GitService, Current>] = &[
    Step {
        require_match: Match::NonEmpty,
        prompt: "Checkout from revision (enter to confirm, esc to cancel):",
        items: Some(branch_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::Exact,
        prompt: "Checkout file (enter to confirm, esc to cancel):",
        items: Some(revision_file_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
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
                require_match: Match::NonEmpty,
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
    reset_row!(
        "w",
        "worktree (only)",
        "Reset the worktree to (enter to confirm, esc to cancel):",
        submit_worktree
    ),
];

/// `x`, `magit-reset-quickly` - the same `git reset` this table's own `m`
/// and `h` rows run, reached without the popup.
///
/// **Both halves now**: `magit-reset-quickly` reads the prefix argument
/// twice, once for `--hard` against `--mixed` and once to word the
/// question, and #123 gave wagit a prefix argument to read. This doc said
/// the second half "has no equivalent here - wagit has no
/// numeric-prefix-argument input at all", which was true when written and
/// is the stale-absolute shape this repo keeps recording.
///
/// Shares `branch_actions::branch_step` for its candidates rather than a
/// second identical wrapper - unlike the cycling-algorithm duplication
/// this repo keeps deliberately separate elsewhere (different write
/// targets), this one varies by nothing at all.
pub(crate) const QUICK_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] = &[Step {
    require_match: Match::NonEmpty,
    prompt: RESET_QUICKLY_PROMPT,
    items: Some(branch_step),
    initial: None,
    // magit words this from the same `current-prefix-arg` it takes `hard`
    // from - `(if current-prefix-arg (concat (bold "Hard") " reset %s to")
    // "Reset %s to")`, magit-reset.el:104. Only the *shape* of that change
    // is matched: wagit's base wording is already its own, naming what is
    // reset where magit names the branch.
    //
    // It has to change, rather than being a nicety. Under `--hard` the
    // plain sentence is actively wrong - the working tree goes too - and
    // the question is the only thing on screen before it does.
    prompt_for: Some(|ctx, _| match ctx {
        crate::modal::PromptCtx::ResetQuickly { hard: true } => {
            std::borrow::Cow::Borrowed(RESET_QUICKLY_HARD_PROMPT)
        }
        _ => std::borrow::Cow::Borrowed(RESET_QUICKLY_PROMPT),
    }),
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

const RESET_QUICKLY_PROMPT: &str = "Reset HEAD and index to (enter to confirm, esc to cancel):";
const RESET_QUICKLY_HARD_PROMPT: &str =
    "Hard reset HEAD, index and working tree to (enter to confirm, esc to cancel):";
