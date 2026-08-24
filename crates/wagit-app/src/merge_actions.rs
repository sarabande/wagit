//! The merge transient's tables, from `magit-merge`'s own
//! `transient--layout`.
//!
//! Magit's merge popup is two popups behind one key. Its Arguments group
//! and its seven merge rows carry `:if-not magit-merge-in-progress-p`; a
//! second Actions group, holding only "Commit merge" and "Abort merge",
//! carries `:if magit-merge-in-progress-p`. So mid-merge the popup shows
//! exactly two rows and nothing else.
//!
//! That needs no new engine primitive: `TransientAction::available` already
//! gates *visibility* (a row that answers false disappears from rendering
//! and from dispatch alike), and the popup's `Ctx` is whatever the caller
//! puts there - here, whether a merge is underway, resolved once when the
//! popup opens.

use crate::transient::{Command, Options, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::merge::{Switches, abort, commit_merge, merge, merge_nocommit, merge_squash};
use wagit_domain::service::prelude::*;

/// Whether a merge is in progress - the popup's whole context.
pub type Merging = bool;

pub fn switches_from(options: &Options) -> Switches {
    Switches {
        ff_only: options.contains("-f"),
        no_ff: options.contains("-n"),
    }
}

const IDLE_SWITCHES: &[Switch] = &[
    Switch {
        key: "-f",
        label: "Fast-forward only (--ff-only)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-n",
        label: "No fast-forward (--no-ff)",
        enabled: true,
        group: "Arguments",
    },
];

/// Magit's Arguments group carries `:if-not magit-merge-in-progress-p`, so
/// mid-merge the popup has no switches at all - there is nothing left to
/// pass them to. `Switch::enabled` is a plain flag rather than a predicate
/// over the popup's context, so the choice is made here, when the popup is
/// built, instead of asking the engine to grow one.
pub fn switches(merging: Merging) -> &'static [Switch] {
    if merging { &[] } else { IDLE_SWITCHES }
}

fn idle(merging: &Merging) -> bool {
    !*merging
}

fn merging(merging: &Merging) -> bool {
    *merging
}

fn never(_ctx: &Merging) -> bool {
    false
}

fn branches(service: &dyn GitService) -> Vec<String> {
    service.list_branches_by_recency().unwrap_or_default()
}

fn submit_merge(
    service: &dyn GitService,
    _ctx: &Merging,
    opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    merge(service, target, switches_from(opts))
}

fn submit_nocommit(
    service: &dyn GitService,
    _ctx: &Merging,
    opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    merge_nocommit(service, target, switches_from(opts))
}

fn submit_squash(
    service: &dyn GitService,
    _ctx: &Merging,
    opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    merge_squash(service, target, switches_from(opts))
}

fn run_commit_merge(
    service: &dyn GitService,
    _ctx: &Merging,
    _opts: &Options,
) -> Result<(), GitError> {
    commit_merge(service)
}

fn run_abort(service: &dyn GitService, _ctx: &Merging, _opts: &Options) -> Result<(), GitError> {
    abort(service)
}

/// A row real Magit has that wagit can't run yet - dimmed in place rather
/// than missing. Still hidden entirely while merging, like its neighbours.
macro_rules! placeholder {
    ($key:expr, $group:expr, $help:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: idle,
            enabled: never,
            command: Command::Immediate(run_abort),
        }
    };
}

macro_rules! picks_a_branch {
    ($key:expr, $help:expr, $prompt:expr, $submit:expr) => {
        TransientAction {
            key: $key,
            group: "Merge",
            help: $help,
            available: idle,
            enabled: |_| true,
            command: Command::NeedsSelection {
                prompt: $prompt,
                items: branches,
                on_submit: $submit,
            },
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Merging, GitError>] = &[
    picks_a_branch!(
        "m",
        "Merge",
        "Merge branch or revision (enter to confirm, esc to cancel):",
        submit_merge
    ),
    placeholder!("e", "Merge", "Merge and edit message"),
    picks_a_branch!(
        "n",
        "Merge but don't commit",
        "Merge without committing (enter to confirm, esc to cancel):",
        submit_nocommit
    ),
    placeholder!("a", "Merge", "Absorb"),
    placeholder!("p", "Merge", "Preview merge"),
    picks_a_branch!(
        "s",
        "Squash merge",
        "Squash merge from (enter to confirm, esc to cancel):",
        submit_squash
    ),
    placeholder!("d", "Merge", "Dissolve"),
    // The other popup: while a merge is underway these two are all Magit
    // shows, and everything above disappears.
    TransientAction {
        key: "m",
        group: "Actions",
        help: "Commit merge",
        available: merging,
        enabled: |_| true,
        command: Command::Immediate(run_commit_merge),
    },
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Abort merge",
        available: merging,
        enabled: |_| true,
        command: Command::Immediate(run_abort),
    },
];
