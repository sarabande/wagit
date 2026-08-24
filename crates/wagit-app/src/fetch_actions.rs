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

use crate::transient::{Command, Options, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::fetch::{
    Switches, fetch_all, fetch_from_pushremote, fetch_from_upstream, fetch_other,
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

fn never(_ctx: &()) -> bool {
    false
}

/// `C`: opens `magit-branch-configure` directly on the checked-out branch -
/// see the module docs for why it doesn't re-prompt the way the branch
/// popup's own `C` does.
pub const OPEN_BRANCH_CONFIGURE: u8 = 1;

/// A row real Magit has that wagit can't run yet - listed in its exact
/// Magit position and dimmed, rather than silently missing.
macro_rules! placeholder {
    ($key:expr, $group:expr, $help:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: |_| true,
            enabled: never,
            command: Command::Immediate(run_upstream),
        }
    };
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
    placeholder!("o", "Fetch", "another branch"),
    placeholder!("r", "Fetch", "explicit refspec"),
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
