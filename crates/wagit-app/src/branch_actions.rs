//! The `b`/Branch transient's actions, ported verbatim (key, group, help,
//! ordering) from a real Magit's `magit-branch` transient - dumped against
//! a scratch repo via headless Doom Emacs, the same recipe as
//! `dispatch_actions`/`log_actions`. **Eight rows run** - `b`/`c` plus
//! `x` reset, `u` upstream toggle, `C` configure and the cycling
//! config-variable rows - and six stay dimmed (`placeholder!`). This said
//! "only `b` ... and `c` ... are wired up; every other row is a real Magit
//! row wagit can't run yet" until 2026-08-23, years of features after it
//! stopped being true; prefer naming the live set to writing "every".
//! `o`/`w`/`W`/`h`/`H` and the `-r
//! --recurse-submodules` switch are hidden at real Magit's default
//! transient verbosity too, so they're omitted entirely rather than dimmed.
//!
//! The `do_checkout`/`do_create_and_checkout`/`checkout_candidates` pure
//! functions this wires up now live in `wagit_domain::branch` (Task 5).

use crate::transient::{Command, Options, Step, TransientAction};
use wagit_domain::GitError;
use wagit_domain::branch::{
    checkout_candidates, delete, do_checkout, do_create_and_checkout, local_branch_candidates,
    rename, reset,
};
use wagit_domain::service::prelude::*;

pub const SWITCHES: &[crate::transient::Switch] = &[];

fn submit_checkout(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    do_checkout(service, text)
}

fn submit_create_and_checkout(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    do_create_and_checkout(service, text)
}

/// The checked-out branch, which `m` renames and which heads the popup's
/// Configure column.
pub type Current = String;

fn always(_ctx: &Current) -> bool {
    true
}
fn never(_ctx: &Current) -> bool {
    false
}

pub const CYCLE_REBASE: u8 = 1;
pub const CYCLE_PUSH_REMOTE: u8 = 2;
pub const CYCLE_PULL_REBASE: u8 = 3;
pub const CYCLE_REMOTE_PUSH_DEFAULT: u8 = 4;
pub const CYCLE_AUTO_SETUP_MERGE: u8 = 5;
pub const CYCLE_AUTO_SETUP_REBASE: u8 = 6;
/// `C`: always re-prompts for a branch (`magit-branch-configure`'s own
/// `interactive` spec only reuses the ambient scope when
/// `transient-current-command` is *not* `magit-branch`, which it always is
/// here), then opens `CONFIGURE_ACTIONS` on whichever one was picked.
pub const OPEN_CONFIGURE: u8 = 7;
/// `u`, `magit-branch.<branch>.merge/remote` - a pure toggle, checked
/// against the source (`magit-branch.el`'s `magit--git-branch:upstream`):
/// `transient-infix-read` unsets outright when a value is already cached,
/// and only prompts (`magit-read-upstream-branch`) when there is none. Both
/// halves are handled in `App::toggle_upstream` rather than here, since the
/// decision needs a live config read this table's static rows can't make.
pub const TOGGLE_UPSTREAM: u8 = 8;

/// A cycling row's variable template - `{}` for the branch on the four
/// that are branch-scoped, no `{}` at all on the two repository-wide ones
/// (`variable_name`'s replace is then a no-op) - and where its choices
/// come from. Two of the six need a fresh remotes list rather than a fixed
/// one, unlike every cycling row `remote_actions` has.
pub enum Choices {
    Fixed(&'static [&'static str]),
    Remotes,
}

impl Choices {
    pub fn resolve(&self, service: &dyn GitService) -> Vec<String> {
        match self {
            Choices::Fixed(values) => values.iter().map(|v| v.to_string()).collect(),
            Choices::Remotes => service.list_remotes().unwrap_or_default(),
        }
    }
}

/// The variable template and choices for a tag one of this module's
/// cycling rows dispatches - `magit--git-variable:choices`, read the same
/// way `remote_actions::cycle_for` is. `:fallback` (`branch.rebase` falls
/// back to `pull.rebase`, `branch.pushRemote` to `remote.pushDefault`) is
/// display-only in magit and skipped for the same reason it is there.
pub fn cycle_for(tag: u8) -> Option<(&'static str, Choices)> {
    Some(match tag {
        CYCLE_REBASE => ("branch.{}.rebase", Choices::Fixed(&["true", "false"])),
        CYCLE_PUSH_REMOTE => ("branch.{}.pushRemote", Choices::Remotes),
        CYCLE_PULL_REBASE => ("pull.rebase", Choices::Fixed(&["true", "false"])),
        CYCLE_REMOTE_PUSH_DEFAULT => ("remote.pushDefault", Choices::Remotes),
        CYCLE_AUTO_SETUP_MERGE => (
            "branch.autoSetupMerge",
            Choices::Fixed(&["always", "true", "false"]),
        ),
        CYCLE_AUTO_SETUP_REBASE => (
            "branch.autoSetupRebase",
            Choices::Fixed(&["always", "local", "remote", "never"]),
        ),
        _ => return None,
    })
}

pub fn variable_name(template: &str, ctx: &Current) -> String {
    template.replace("{}", ctx)
}

/// `magit--read-branch-scope`: what `C` always asks first, prefilled with
/// the checked-out branch.
const PICK_BRANCH_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Configure branch (enter to confirm, esc to cancel):",
    items: Some(local_branch_step),
    initial: Some(|service, _| service.current_branch().unwrap_or_default()),
    prompt_for: None,
    answered_by: None,
    choices: None,
}];

/// `magit--read-branch-scope`'s own candidates: local branches only,
/// unlike `branch_step` below (used by rows that genuinely mean "any
/// branch, including a remote-tracking one").
fn local_branch_step(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    local_branch_candidates(service)
}

fn submit_delete(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    delete(service, text)
}

/// Magit reads the branch to rename (defaulting to the current one) and
/// then the new name. wagit's transient runs one input step per command, so
/// this renames the checked-out branch and asks only for the new name -
/// the case that is nearly always meant. The field starts on the existing
/// name, as Magit's does.
fn submit_rename(
    service: &dyn GitService,
    ctx: &Current,
    _opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    rename(service, ctx, text)
}

fn current_name(_service: &dyn GitService, ctx: &Current) -> String {
    ctx.clone()
}

/// `x` here and `b` in the reset popup are one magit command,
/// `magit-branch-reset`: which branch to move, and then what to move it
/// onto. Both tables share this row rather than declaring it twice - in
/// magit it really is the same suffix appearing in two transients.
///
/// Both steps pick from the same candidates, since a branch can be reset to
/// any revision - including another branch, which is the common case.
pub(crate) const RESET_STEPS: &[Step<dyn GitService>] = &[
    Step {
        prompt: "Reset branch (enter to confirm, esc to cancel):",
        items: Some(branch_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
    Step {
        prompt: "Reset it to (enter to confirm, esc to cancel):",
        items: Some(branch_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
];

pub(crate) fn branch_step(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    checkout_candidates(service)
}

/// `u`'s "set" half: `magit-read-upstream-branch`'s own candidates are
/// `magit-list-branch-names` (local + remote-tracking, the same broad list
/// `RESET_STEPS` already uses) with the branch itself deleted - a filter
/// this step's `items` can't reproduce, since `Step<Env>` has no `Ctx`
/// access to know which branch that is. Offering it anyway is a narrow,
/// honest divergence: picking it would fail loudly against a real git
/// error (`--set-upstream-to` on itself), not silently misbehave.
pub(crate) const UPSTREAM_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Set upstream to (enter to confirm, esc to cancel):",
    items: Some(branch_step),
    initial: None,
    prompt_for: None,
    answered_by: None,
    choices: None,
}];

/// `ctx` is the checked-out branch, which is what decides between moving a
/// ref and resetting hard - see `wagit_domain::branch::reset`.
pub(crate) fn submit_reset(
    service: &dyn GitService,
    ctx: &Current,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [branch, to] = answers else {
        unreachable!("RESET_STEPS asks for exactly two")
    };
    reset(service, branch, to, ctx)
}

macro_rules! placeholder {
    ($key:literal, $group:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: never,
            command: Command::NeedsInput {
                prompt: "",
                initial: crate::transient::no_prefill,
                on_submit: submit_checkout,
            },
        }
    };
}

/// A `magit--git-variable:choices` row - see `Choices`/`cycle_for`. No
/// editor: a keypress both answers and runs it, same as
/// `remote_actions::cycle!`.
macro_rules! cycle {
    ($key:literal, $group:literal, $help:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: always,
            command: Command::Dispatch($tag),
        }
    };
}

/// The seven rows `magit-branch`'s own "Configure {branch}"/"Configure
/// repository defaults" groups carry, declared once and reused verbatim in
/// `CONFIGURE_ACTIONS` - both popups head those two groups with exactly
/// the same text (`(concat "Configure " branch)`, and the static
/// "Configure repository defaults"), unlike the remote popup's Variables
/// vs. Configure split, so unlike `remote_actions::variable!` these rows
/// don't need a `$group` parameter at all.
const ROW_DESCRIPTION: TransientAction<dyn GitService, Current, GitError> =
    placeholder!("d", "Configure {}", "description");
const ROW_UPSTREAM: TransientAction<dyn GitService, Current, GitError> = TransientAction {
    key: "u",
    group: "Configure {}",
    help: "merge/remote",
    available: always,
    enabled: always,
    command: Command::Dispatch(TOGGLE_UPSTREAM),
};
const ROW_REBASE: TransientAction<dyn GitService, Current, GitError> =
    cycle!("r", "Configure {}", "branch.{}.rebase", CYCLE_REBASE);
const ROW_PUSH_REMOTE: TransientAction<dyn GitService, Current, GitError> = cycle!(
    "p",
    "Configure {}",
    "branch.{}.pushRemote",
    CYCLE_PUSH_REMOTE
);
const ROW_PULL_REBASE: TransientAction<dyn GitService, Current, GitError> = cycle!(
    "R",
    "Configure repository defaults",
    "pull.rebase",
    CYCLE_PULL_REBASE
);
const ROW_REMOTE_PUSH_DEFAULT: TransientAction<dyn GitService, Current, GitError> = cycle!(
    "P",
    "Configure repository defaults",
    "remote.pushDefault",
    CYCLE_REMOTE_PUSH_DEFAULT
);
const ROW_UPDATE_DEFAULT_BRANCH: TransientAction<dyn GitService, Current, GitError> = placeholder!(
    "B",
    "Configure repository defaults",
    "Update default branch"
);

pub const ACTIONS: &[TransientAction<dyn GitService, Current, GitError>] = &[
    // Magit heads this column with a *dynamic* description - "Configure "
    // plus the branch name - which is exactly what the transient's `{}`
    // subject substitution renders, the same mechanism the push popup uses.
    ROW_DESCRIPTION,
    ROW_UPSTREAM,
    ROW_REBASE,
    ROW_PUSH_REMOTE,
    TransientAction {
        key: "b",
        group: "Checkout",
        help: "branch/revision",
        available: always,
        enabled: |_| true,
        command: Command::NeedsSelection {
            prompt: "Checkout branch or revision (enter to confirm, esc to cancel):",
            items: checkout_candidates,
            on_submit: submit_checkout,
        },
    },
    placeholder!("l", "Checkout", "local branch"),
    TransientAction {
        key: "c",
        group: "",
        help: "new branch",
        available: always,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: "Name for new branch, created at HEAD (enter to confirm, esc to cancel):",
            initial: crate::transient::no_prefill,
            on_submit: submit_create_and_checkout,
        },
    },
    placeholder!("s", "", "new spin-off"),
    placeholder!("n", "Create", "new branch"),
    placeholder!("S", "Create", "new spin-out"),
    // Always re-prompts for a branch - see `OPEN_CONFIGURE`'s own docs.
    TransientAction {
        key: "C",
        group: "Do",
        help: "configure...",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: OPEN_CONFIGURE,
            steps: PICK_BRANCH_STEPS,
        },
    },
    TransientAction {
        key: "m",
        group: "Do",
        help: "rename",
        available: always,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: "Rename the current branch to (enter to confirm, esc to cancel):",
            initial: current_name,
            on_submit: submit_rename,
        },
    },
    TransientAction {
        key: "x",
        group: "Do",
        help: "reset",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: RESET_STEPS,
            on_submit: submit_reset,
        },
    },
    TransientAction {
        key: "k",
        group: "Do",
        help: "delete",
        available: always,
        enabled: |_| true,
        command: Command::NeedsSelection {
            prompt: "Delete branch (enter to confirm, esc to cancel):",
            items: checkout_candidates,
            on_submit: submit_delete,
        },
    },
    ROW_PULL_REBASE,
    ROW_REMOTE_PUSH_DEFAULT,
    ROW_UPDATE_DEFAULT_BRANCH,
];

/// `magit-branch-configure`'s own layout: the same seven rows as `b`'s own
/// Configure columns (`ROW_*`, unchanged - both popups head those two
/// groups with identical text), plus a third group neither the branch nor
/// the remote popup's top level carries at all.
pub const CONFIGURE_ACTIONS: &[TransientAction<dyn GitService, Current, GitError>] = &[
    ROW_DESCRIPTION,
    ROW_UPSTREAM,
    ROW_REBASE,
    ROW_PUSH_REMOTE,
    ROW_PULL_REBASE,
    ROW_REMOTE_PUSH_DEFAULT,
    ROW_UPDATE_DEFAULT_BRANCH,
    cycle!(
        "a m",
        "Configure branch creation",
        "branch.autoSetupMerge",
        CYCLE_AUTO_SETUP_MERGE
    ),
    cycle!(
        "a r",
        "Configure branch creation",
        "branch.autoSetupRebase",
        CYCLE_AUTO_SETUP_REBASE
    ),
];
