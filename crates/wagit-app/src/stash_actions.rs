//! The stash transient's `SWITCHES`/`ACTIONS` table and adapters onto
//! `wagit_domain::stash`'s pure functions.
//!
//! The `Stash`/`Snapshot` columns' index-only and worktree-only variants
//! stay dimmed: Magit implements those with a temporary-commit dance rather
//! than a `git stash` flag, so they aren't a switch away.

use crate::transient::{Command, Options, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::stash::{Switches, apply, format_patch, pop, push, push_keeping_index, snapshot};

pub const SWITCHES: &[crate::transient::Switch] = &[
    crate::transient::Switch {
        key: "-u",
        label: "Also save untracked files (--include-untracked)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-a",
        label: "Also save untracked and ignored files (--all)",
        enabled: true,
        group: "Arguments",
    },
];

/// Dropping is irreversible, so it doesn't run from the popup - the tag is
/// handed back to `App`, which opens a confirmation carrying the stash
/// index this popup was opened on.
pub const CONFIRM_DROP: u8 = 0;

pub fn switches_from(options: &Options) -> Switches {
    Switches {
        include_untracked: options.contains("-u"),
        all: options.contains("-a"),
    }
}

const MESSAGE_PROMPT: &str =
    "Stash message (enter to confirm, empty for git's default, esc to cancel):";

fn submit_push(
    service: &dyn GitService,
    _ctx: &Option<u32>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    push(service, switches_from(opts), text)
}

fn submit_push_keeping_index(
    service: &dyn GitService,
    _ctx: &Option<u32>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    push_keeping_index(service, switches_from(opts), text)
}

fn submit_snapshot(
    service: &dyn GitService,
    _ctx: &Option<u32>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    snapshot(service, switches_from(opts), text)
}

fn run_apply(
    service: &dyn GitService,
    target: &Option<u32>,
    _opts: &Options,
) -> Result<(), GitError> {
    apply(service, target.expect("available() guarantees Some"))
}

fn run_pop(
    service: &dyn GitService,
    target: &Option<u32>,
    _opts: &Options,
) -> Result<(), GitError> {
    pop(service, target.expect("available() guarantees Some"))
}

/// `f`: like `a`/`p`, no re-prompt for the stash - `magit-stash-format-patch`'s
/// own `(interactive (list (magit-read-stash ...)))` default is exactly the
/// one under point anyway, the same faithful simplification `a`/`p`/`b`/`B`
/// already make.
fn run_format_patch(
    service: &dyn GitService,
    target: &Option<u32>,
    _opts: &Options,
) -> Result<(), GitError> {
    format_patch(service, target.expect("available() guarantees Some"))
}

/// `b` and `B` both need a stash to transform, so like Apply/Pop/Drop they
/// are only offered with one under point.
fn submit_branch(
    service: &dyn GitService,
    target: &Option<u32>,
    _opts: &Options,
    name: &str,
) -> Result<(), GitError> {
    let Some(index) = target else { return Ok(()) };
    wagit_domain::stash::branch(service, *index, name)
}

fn submit_branch_here(
    service: &dyn GitService,
    target: &Option<u32>,
    _opts: &Options,
    name: &str,
) -> Result<(), GitError> {
    let Some(index) = target else { return Ok(()) };
    wagit_domain::stash::branch_here(service, *index, name)
}

fn has_target(target: &Option<u32>) -> bool {
    target.is_some()
}
fn always(_target: &Option<u32>) -> bool {
    true
}
fn never(_target: &Option<u32>) -> bool {
    false
}

pub const ACTIONS: &[TransientAction<dyn GitService, Option<u32>, GitError>] = &[
    TransientAction {
        key: "z",
        group: "Stash",
        help: "both",
        available: always,
        enabled: always,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_push,
        },
    },
    TransientAction {
        key: "i",
        group: "Stash",
        help: "index",
        available: always,
        enabled: never,
        command: Command::Immediate(run_apply),
    },
    TransientAction {
        key: "w",
        group: "Stash",
        help: "worktree",
        available: always,
        enabled: never,
        command: Command::Immediate(run_apply),
    },
    TransientAction {
        key: "x",
        group: "Stash",
        help: "keeping index",
        available: always,
        enabled: always,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_push_keeping_index,
        },
    },
    TransientAction {
        key: "Z",
        group: "Snapshot",
        help: "both",
        available: always,
        enabled: always,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_snapshot,
        },
    },
    TransientAction {
        key: "I",
        group: "Snapshot",
        help: "index",
        available: always,
        enabled: never,
        command: Command::Immediate(run_apply),
    },
    TransientAction {
        key: "W",
        group: "Snapshot",
        help: "worktree",
        available: always,
        enabled: never,
        command: Command::Immediate(run_apply),
    },
    TransientAction {
        key: "r",
        group: "Snapshot",
        help: "to wip ref",
        available: always,
        enabled: never,
        command: Command::Immediate(run_apply),
    },
    TransientAction {
        key: "a",
        group: "Use",
        help: "Apply",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_apply),
    },
    TransientAction {
        key: "p",
        group: "Use",
        help: "Pop",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_pop),
    },
    TransientAction {
        key: "k",
        group: "Use",
        help: "Drop",
        available: has_target,
        enabled: |_| true,
        command: Command::Dispatch(CONFIRM_DROP),
    },
    TransientAction {
        key: "l",
        group: "Inspect",
        help: "List",
        available: always,
        enabled: never,
        command: Command::Immediate(run_apply),
    },
    TransientAction {
        key: "v",
        group: "Inspect",
        help: "Show",
        available: always,
        enabled: never,
        command: Command::Immediate(run_apply),
    },
    TransientAction {
        key: "b",
        group: "Transform",
        help: "Branch",
        available: has_target,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: "Branch name, starting where the stash was made (enter to confirm, esc to cancel):",
            initial: crate::transient::no_prefill,
            on_submit: submit_branch,
        },
    },
    TransientAction {
        key: "B",
        group: "Transform",
        help: "Branch here",
        available: has_target,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: "Branch name, starting here (enter to confirm, esc to cancel):",
            initial: crate::transient::no_prefill,
            on_submit: submit_branch_here,
        },
    },
    TransientAction {
        key: "f",
        group: "Transform",
        help: "Format patch",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_format_patch),
    },
];
