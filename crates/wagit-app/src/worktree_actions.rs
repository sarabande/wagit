//! The worktree transient's table, from `magit-worktree`'s own layout,
//! dumped at `transient-default-level 4`:
//!
//! ```text
//! [Create new]
//!   b  worktree              magit-worktree-checkout
//!   c  branch and worktree   magit-worktree-branch
//! [Commands]
//!   m  Move worktree         magit-worktree-move
//!   k  Delete worktree       magit-worktree-delete
//!   g  Visit worktree        magit-worktree-status
//! ```
//!
//! There is deliberately **no Worktrees section** in the status buffer:
//! `magit-insert-worktrees` exists but is not in the default
//! `magit-status-sections-hook` (all sixteen entries dumped, absent), and
//! it self-suppresses when there is only one worktree anyway. The whole
//! feature is this popup.
//!
//! Two different exclusions live here, and they are easy to conflate:
//! `g` excludes the worktree you are already in (visiting it is a no-op),
//! while `m`/`k` exclude the *main* one - it owns the shared `.git`
//! directory. Magit excludes it from the candidates the same way, passing
//! `(cdr (magit-list-worktrees))` to its `completing-read`; its extra
//! `user-error` guards the case where a worktree is at *point*, which
//! cannot arise here because there is no worktree section to stand on.
//!
//! `b` and `c` end in `magit-diff-visit-directory`, so creating a worktree
//! also moves you into it. That is why they hand back a path to re-open at
//! rather than being plain jobs.

use crate::transient::{Command, Match, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::Worktree;

/// Magit's worktree transient has no switches at all.
pub const SWITCHES: &[Switch] = &[];

/// The popup's context: nothing, because every question it asks is
/// answered by a fresh `list_worktrees` at the moment the picker opens.
/// Resolving the list once when the popup opened would go stale the
/// instant a row created or deleted one.
pub type Ctx = ();

fn always(_ctx: &Ctx) -> bool {
    true
}

fn worktrees(service: &dyn GitService) -> Vec<Worktree> {
    service.list_worktrees().unwrap_or_default()
}

/// `Z g`'s candidates: every worktree except the one we are standing in.
/// Magit deletes `(magit-toplevel)` from the list for exactly this reason.
fn visitable<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    worktrees(service)
        .into_iter()
        .filter(|w| !w.is_current)
        .map(|w| w.path)
        .collect()
}

/// `Z m`/`Z k`'s candidates: every worktree except the main one, which
/// magit refuses outright - moving or deleting it would take the shared
/// `.git` directory with it.
fn linked_only<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    worktrees(service)
        .into_iter()
        .filter(|w| !w.is_main)
        .map(|w| w.path)
        .collect()
}

fn branch_or_commit<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    wagit_domain::branch::checkout_candidates(service)
}

/// The directory magit offers by default, from
/// `magit-read-worktree-directory-sibling`: a sibling of the current
/// worktree named `<current-worktree-name>_<branch>`, with slashes in the
/// branch replaced by dashes. From `wagit` on `feat/x` that is
/// `../wagit_feat-x`.
fn sibling_default(service: &dyn GitService, branch: &str) -> String {
    let current = worktrees(service)
        .into_iter()
        .find(|w| w.is_current)
        .map(|w| w.path)
        .unwrap_or_default();
    let path = std::path::Path::new(&current);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("worktree");
    // Magit takes the prefix up to the first underscore, so repeatedly
    // branching from a worktree does not stack suffixes.
    let prefix = name.split('_').next().unwrap_or(name);
    let suffix = branch.replace('/', "-");
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    parent
        .join(format!("{prefix}_{suffix}"))
        .to_string_lossy()
        .into_owned()
}

/// The directory prefill for both create rows. In each the ref the
/// worktree is named after is answer 0 - `Z b` asks for a commit first,
/// `Z c` for a branch first - so one function serves both.
fn dir_for_answers<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> String {
    sibling_default(service, answers.first().map(String::as_str).unwrap_or(""))
}

/// `Z b` asks for the commit first and the directory second, because the
/// directory's default is computed *from* the commit - magit passes the
/// branch into `magit-read-worktree-directory-function`.
const CHECKOUT_STEPS: &[Step<dyn GitService, Ctx>] = &[
    Step {
        require_match: Match::NonEmpty,
        prompt: "In new worktree; checkout (enter to confirm, esc to cancel):",
        items: Some(branch_or_commit),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::Free,
        prompt: "Create worktree at (enter to confirm, esc to cancel):",
        items: None,
        initial: Some(dir_for_answers),
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

/// `Z c` asks branch, then start-point, then directory - magit's
/// `magit-branch-read-args` is the first two, and the directory follows for
/// the same reason as `Z b`.
const BRANCH_STEPS: &[Step<dyn GitService, Ctx>] = &[
    Step {
        require_match: Match::Free,
        prompt: "In new worktree; checkout new branch (enter to confirm, esc to cancel):",
        items: None,
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::NonEmpty,
        prompt: "Starting at (enter to confirm, esc to cancel):",
        items: Some(branch_or_commit),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::Free,
        prompt: "Create worktree at (enter to confirm, esc to cancel):",
        items: None,
        initial: Some(dir_for_answers),
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

const MOVE_STEPS: &[Step<dyn GitService, Ctx>] = &[
    Step {
        require_match: Match::Exact,
        prompt: "Move worktree (enter to confirm, esc to cancel):",
        items: Some(linked_only),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::Free,
        prompt: "Move worktree to (enter to confirm, esc to cancel):",
        items: None,
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

const DELETE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Delete worktree (enter to confirm, esc to cancel):",
    items: Some(linked_only),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

const VISIT_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Show status for worktree (enter to confirm, esc to cancel):",
    items: Some(visitable),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// Tags handed back to `App::dispatch_from_modal`. These rows are not jobs:
/// creating or visiting a worktree ends by re-pointing the session, which
/// is the session's business rather than a worker's - the same split the
/// diff popup already draws.
pub const VISIT_WORKTREE: u8 = 0;
pub const CREATE_WORKTREE: u8 = 1;
pub const CREATE_BRANCH_WORKTREE: u8 = 2;
pub const DELETE_WORKTREE: u8 = 3;

fn submit_move(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [from, to] = answers else {
        unreachable!("MOVE_STEPS asks for exactly two")
    };
    service.worktree_move(from, to)
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "b",
        group: "Create new",
        help: "worktree",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: CREATE_WORKTREE,
            steps: CHECKOUT_STEPS,
        },
    },
    TransientAction {
        key: "c",
        group: "Create new",
        help: "branch and worktree",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: CREATE_BRANCH_WORKTREE,
            steps: BRANCH_STEPS,
        },
    },
    // A move changes no history and needs no confirmation, so unlike the
    // other four it is an ordinary job.
    TransientAction {
        key: "m",
        group: "Commands",
        help: "Move worktree",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: MOVE_STEPS,
            on_submit: submit_move,
        },
    },
    TransientAction {
        key: "k",
        group: "Commands",
        help: "Delete worktree",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: DELETE_WORKTREE,
            steps: DELETE_STEPS,
        },
    },
    TransientAction {
        key: "g",
        group: "Commands",
        help: "Visit worktree",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: VISIT_WORKTREE,
            steps: VISIT_STEPS,
        },
    },
];
