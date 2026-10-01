//! The fetch transient's `SWITCHES`/`ACTIONS` tables and adapters onto
//! `wagit_domain::fetch`'s pure functions.
//!
//! Layout dumped from a real Doom Emacs (`magit-fetch`'s
//! `transient--layout`) rather than recalled, same recipe as the branch
//! popup. `--unshallow` is level 7 and `transient-default-level` is 4, so
//! it is omitted entirely - Magit doesn't show it either at default
//! verbosity.
//!
//! `C` runs `magit-branch-configure` directly on the checked-out branch,
//! unlike the branch popup's own `C` - `magit-branch-configure`'s
//! `interactive` spec only re-prompts when `transient-current-command` is
//! `magit-branch`, which it never is here.

use crate::transient::{Command, Match, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::fetch::{
    Switches, fetch_all, fetch_from_pushremote, fetch_from_upstream, fetch_other, fetch_ref,
};
use wagit_domain::service::prelude::*;

pub fn switches_from(options: &Options) -> Switches {
    Switches {
        prune: options.contains("-p"),
        tags: options.contains("-t"),
        force: options.contains("-F"),
    }
}

pub const SWITCHES: &[Switch] = &[
    Switch {
        key: "-p",
        label: "Prune deleted branches (--prune)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-t",
        label: "Fetch all tags (--tags)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-F",
        label: "Force (--force)",
        enabled: true,
        group: "Arguments",
    },
];

fn run_pushremote(service: &dyn GitService, _ctx: &(), opts: &Options) -> Result<(), GitError> {
    fetch_from_pushremote(service, switches_from(opts))
}

fn run_upstream(service: &dyn GitService, _ctx: &(), opts: &Options) -> Result<(), GitError> {
    fetch_from_upstream(service, switches_from(opts))
}

fn run_all(service: &dyn GitService, _ctx: &(), opts: &Options) -> Result<(), GitError> {
    fetch_all(service, switches_from(opts))
}

fn submit_other(
    service: &dyn GitService,
    _ctx: &(),
    opts: &Options,
    remote: &str,
) -> Result<(), GitError> {
    fetch_other(service, remote, switches_from(opts))
}

fn remotes(service: &dyn GitService) -> Vec<String> {
    service.list_remotes().unwrap_or_default()
}

/// `C`: opens `magit-branch-configure` directly on the checked-out branch -
/// see the module docs for why it doesn't re-prompt the way the branch
/// popup's own `C` does.
pub const OPEN_BRANCH_CONFIGURE: u8 = 1;

/// The first step of both `o` and `r`: `magit-read-remote-or-url`, whose
/// candidates are the remotes with three url prefixes `nconc`ed on, and
/// whose DEFAULT is the current remote.
///
/// wagit shows that default by prefilling the editor - the same analogue
/// `M`'s own `C` picker uses. The cost is magit's: with text in the line
/// the picker filters to what matches it, so reaching a url prefix means
/// clearing the prefill first, where in Emacs an empty minibuffer already
/// means "the default".
fn remote_or_url<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    let mut candidates = remotes(service);
    candidates.extend(["https://", "git://", "git@"].map(str::to_string));
    candidates
}

fn current_remote<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> String {
    service.current_remote().unwrap_or_default()
}

const REMOTE_STEP: Step<dyn GitService, ()> = Step {
    require_match: Match::NonEmpty,
    prompt: "Fetch from remote or url",
    items: Some(remote_or_url),
    initial: Some(current_remote),
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
};

/// `magit-read-remote-branch`'s candidates, with a remote already chosen:
/// `magit-list-remote-branch-names REMOTE t`, the local tracking refs
/// named relative to that remote. Typed text still wins when it matches
/// none of them (`REQUIRE-MATCH` is `'any`), which is what makes fetching
/// a branch this repository has never seen possible at all.
fn remote_branches<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> Vec<String> {
    answers
        .first()
        .and_then(|remote| service.list_remote_branches(remote).ok())
        .unwrap_or_default()
}

/// `magit-read-refspec`'s candidates: every ref the remote advertises,
/// `git ls-remote` - so this picker makes a network call when it opens,
/// as magit's own does ("Determining available refs...").
fn advertised_refs<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> Vec<String> {
    answers
        .first()
        .and_then(|remote| service.remote_refs(remote).ok())
        .unwrap_or_default()
}

/// `o`, magit's `magit-fetch-branch`.
const BRANCH_STEPS: &[Step<dyn GitService, ()>] = &[
    REMOTE_STEP,
    Step {
        require_match: Match::NonEmpty,
        prompt: "Fetch branch",
        items: Some(remote_branches),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

/// `r`, magit's `magit-fetch-refspec`. Same two answers as `o` and the
/// same argv - only the second reader differs.
const REFSPEC_STEPS: &[Step<dyn GitService, ()>] = &[
    REMOTE_STEP,
    Step {
        require_match: Match::NonEmpty,
        prompt: "Fetch using refspec",
        items: Some(advertised_refs),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

fn submit_ref(
    service: &dyn GitService,
    _ctx: &(),
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [remote, refspec] = answers else {
        unreachable!("both step lists ask for exactly two")
    };
    if remote.is_empty() || refspec.is_empty() {
        return Ok(());
    }
    fetch_ref(service, remote, refspec, switches_from(opts))
}

pub const ACTIONS: &[TransientAction<dyn GitService, (), GitError>] = &[
    TransientAction {
        key: "p",
        group: "Fetch from",
        help: "pushRemote",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_pushremote),
    },
    TransientAction {
        key: "u",
        group: "Fetch from",
        help: "upstream",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_upstream),
    },
    TransientAction {
        key: "e",
        group: "Fetch from",
        help: "elsewhere",
        available: |_| true,
        enabled: |_| true,
        command: Command::NeedsSelection {
            prompt: "Fetch from remote (enter to confirm, esc to cancel):",
            items: remotes,
            require_match: Match::Exact,
            on_submit: submit_other,
        },
    },
    TransientAction {
        key: "a",
        group: "Fetch from",
        help: "all remotes",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_all),
    },
    TransientAction {
        key: "o",
        group: "Fetch",
        help: "another branch",
        available: |_| true,
        enabled: |_| true,
        command: Command::Steps {
            steps: BRANCH_STEPS,
            on_submit: submit_ref,
        },
    },
    TransientAction {
        key: "r",
        group: "Fetch",
        help: "explicit refspec",
        available: |_| true,
        enabled: |_| true,
        command: Command::Steps {
            steps: REFSPEC_STEPS,
            on_submit: submit_ref,
        },
    },
    // The same command the submodule popup's `f` runs:
    // `magit-fetch-modules` invoked without a prefix argument, whose
    // prefix carries `("--verbose" "--jobs=4")` as its `:value`. Its own
    // switches are only reachable *with* one, which wagit has no
    // equivalent of.
    TransientAction {
        key: "m",
        group: "Fetch",
        help: "submodules",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(|service, _ctx, _opts| service.fetch_modules()),
    },
    TransientAction {
        key: "C",
        group: "Configure",
        help: "variables...",
        available: |_| true,
        enabled: |_| true,
        command: Command::Dispatch(OPEN_BRANCH_CONFIGURE),
    },
];
