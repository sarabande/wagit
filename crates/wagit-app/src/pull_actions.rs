//! The pull transient's tables, dumped from a real `magit-pull` layout.
//!
//! Magit's pull popup carries fetch rows too (its *Fetch from* group), so
//! that you can look before you leap without leaving the popup - those
//! reuse `wagit_domain::fetch` rather than getting a second implementation.
//! `--autostash` is level 7, above the default verbosity, so it is omitted
//! the way `--unshallow` is in the fetch popup.
//!
//! `r`/`C` both run, and both against the checked-out branch: `r` is
//! `branch.<name>.rebase`, the identical cycling row `branch_actions`
//! already declares (`branch_actions::cycle_for`/`CYCLE_REBASE` are
//! reused rather than redeclared - only which branch to substitute
//! differs, and that is resolved fresh here rather than carried in `Ctx`,
//! which this popup's is `()`). `C` opens `magit-branch-configure`
//! directly, the same as the fetch popup's own `C` and for the same
//! reason (see its module docs).

use crate::transient::{Command, Options, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::fetch::{Switches as FetchSwitches, fetch_all_pruning};
use wagit_domain::pull::{Switches, pull_from, pull_from_pushremote, pull_from_upstream};
use wagit_domain::service::prelude::*;

pub fn switches_from(options: &Options) -> Switches {
    Switches {
        ff_only: options.contains("-f"),
        rebase: options.contains("-r"),
        force: options.contains("-F"),
    }
}

pub const SWITCHES: &[Switch] = &[
    Switch {
        key: "-f",
        label: "Fast-forward only (--ff-only)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-r",
        label: "Rebase local commits (--rebase)",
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
    pull_from_pushremote(service, switches_from(opts))
}

fn run_upstream(service: &dyn GitService, _ctx: &(), opts: &Options) -> Result<(), GitError> {
    pull_from_upstream(service, switches_from(opts))
}

fn submit_elsewhere(
    service: &dyn GitService,
    _ctx: &(),
    opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    pull_from(service, target, switches_from(opts))
}

fn branches(service: &dyn GitService) -> Vec<String> {
    service.list_branches_by_recency().unwrap_or_default()
}

/// The popup's own fetch rows. `F` prunes because that is what the row
/// says, not because `-p` is set - there is no `-p` in this popup.
fn run_fetch_all(service: &dyn GitService, _ctx: &(), _opts: &Options) -> Result<(), GitError> {
    fetch_all_pruning(service, FetchSwitches::default(), false)
}

fn run_fetch_all_prune(
    service: &dyn GitService,
    _ctx: &(),
    _opts: &Options,
) -> Result<(), GitError> {
    fetch_all_pruning(service, FetchSwitches::default(), true)
}

fn never(_ctx: &()) -> bool {
    false
}

/// `r`: cycles `branch.<name>.rebase` on the checked-out branch - reuses
/// `branch_actions::cycle_for(branch_actions::CYCLE_REBASE)` for the
/// template/choices, this tag only for its own dispatch.
pub const CYCLE_BRANCH_REBASE: u8 = 1;
/// `C`: opens `magit-branch-configure` directly - see the module docs.
pub const OPEN_BRANCH_CONFIGURE: u8 = 2;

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
    // Magit heads this column "Pull into <branch> from"; `{}` is the
    // subject the popup is opened with, as the push popup already does.
    TransientAction {
        key: "p",
        group: "Pull into {} from",
        help: "pushRemote",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_pushremote),
    },
    TransientAction {
        key: "u",
        group: "Pull into {} from",
        help: "upstream",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_upstream),
    },
    TransientAction {
        key: "e",
        group: "Pull into {} from",
        help: "elsewhere",
        available: |_| true,
        enabled: |_| true,
        command: Command::NeedsSelection {
            prompt: "Pull from branch (enter to confirm, esc to cancel):",
            items: branches,
            on_submit: submit_elsewhere,
        },
    },
    TransientAction {
        key: "f",
        group: "Fetch from",
        help: "remotes",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_fetch_all),
    },
    TransientAction {
        key: "F",
        group: "Fetch from",
        help: "remotes and prune",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_fetch_all_prune),
    },
    placeholder!("o", "Fetch", "another branch"),
    placeholder!("s", "Fetch", "explicit refspec"),
    placeholder!("m", "Fetch", "submodules"),
    TransientAction {
        key: "r",
        group: "Configure",
        help: "branch.{}.rebase",
        available: |_| true,
        enabled: |_| true,
        command: Command::Dispatch(CYCLE_BRANCH_REBASE),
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
