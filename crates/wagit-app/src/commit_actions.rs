//! The commit-transient's `SWITCHES`/`ACTIONS` table and adapters onto the
//! 11 pure functions in `wagit_domain::commit` - the popup-wiring half that
//! the pure functions live in `wagit-domain` so they can be tested
//! without any popup machinery, and the table that binds keys to them
//! lives here.

use crate::transient::{Command, Options, TransientAction};
use wagit_domain::GitError;
use wagit_domain::commit::{
    Switches, alter, amend, augment, commit, extend, fixup, instant_fixup, instant_squash, revise,
    reword, squash,
};
use wagit_domain::service::prelude::*;

pub fn switches_from(options: &Options) -> Switches {
    Switches {
        all: options.contains("-a"),
        allow_empty: options.contains("-e"),
        no_verify: options.contains("-n"),
        reset_author: options.contains("-R"),
    }
}

pub const SWITCHES: &[crate::transient::Switch] = &[
    crate::transient::Switch {
        key: "-a",
        label: "Stage all modified and deleted files (--all)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-e",
        label: "Allow empty commit (--allow-empty)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-v",
        label: "Show diff of changes to be committed (--verbose)",
        enabled: false,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-n",
        label: "Disable hooks (--no-verify)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-R",
        label: "Claim authorship and reset author date (--reset-author)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-A",
        label: "Override the author (--author)",
        enabled: false,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-C",
        label: "Reuse commit message (--reuse-message)",
        enabled: false,
        group: "Arguments",
    },
];

/// Magit's Amend and Reword present HEAD's existing message for editing
/// rather than a blank field, so the common gesture - adjust the wording,
/// or accept it unchanged - is one keystroke. An empty field made "keep the
/// message" impossible to express, and submitting it made git abort.
fn head_message(service: &dyn GitService, _ctx: &Option<String>) -> String {
    service
        .recent_commits(1)
        .ok()
        .and_then(|c| c.into_iter().next())
        .map(|c| c.summary)
        .unwrap_or_default()
}

const MESSAGE_PROMPT: &str = "Commit message (enter to confirm, esc to cancel):";

fn run_fixup(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
) -> Result<(), GitError> {
    let s = switches_from(opts);
    fixup(
        service,
        target.as_deref().expect("available() guarantees Some"),
        s.no_verify,
        s.all,
    )
}

fn run_squash(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
) -> Result<(), GitError> {
    let s = switches_from(opts);
    squash(
        service,
        target.as_deref().expect("available() guarantees Some"),
        s.no_verify,
        s.all,
    )
}

fn run_instant_fixup(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
) -> Result<(), GitError> {
    instant_fixup(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts).no_verify,
    )
}

fn submit_commit(
    service: &dyn GitService,
    _target: &Option<String>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    commit(service, switches_from(opts), text)
}

fn submit_amend(
    service: &dyn GitService,
    _target: &Option<String>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    amend(service, switches_from(opts).no_verify, text)
}

fn submit_reword(
    service: &dyn GitService,
    _target: &Option<String>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    reword(service, switches_from(opts).no_verify, text)
}

fn submit_alter(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    alter(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts).no_verify,
        text,
    )
}

fn submit_augment(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    augment(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts).no_verify,
        text,
    )
}

fn submit_revise(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    revise(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts).no_verify,
        text,
    )
}

fn submit_instant_squash(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    instant_squash(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts).no_verify,
        text,
    )
}

/// A real Magit row wagit can't run yet: listed in its exact position,
/// greyed and inert.
///
/// `available` is passed rather than fixed, so a placeholder is exactly as
/// available as the column it joins. A row in "Edit and rebase" that showed
/// unconditionally would make that whole column appear with no commit at
/// point, where its real rows are gated on one.
macro_rules! placeholder {
    ($key:literal, $group:literal, $help:literal, $available:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: $available,
            enabled: |_| false,
            command: Command::Dispatch(255),
        }
    };
}

fn has_target(target: &Option<String>) -> bool {
    target.is_some()
}
fn always(_target: &Option<String>) -> bool {
    true
}

pub const ACTIONS: &[TransientAction<dyn GitService, Option<String>, GitError>] = &[
    TransientAction {
        key: "c",
        group: "Create",
        help: "Commit",
        available: always,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_commit,
        },
    },
    TransientAction {
        key: "e",
        group: "Edit HEAD",
        help: "Extend",
        available: always,
        enabled: |_| true,
        command: Command::Immediate(run_extend),
    },
    TransientAction {
        key: "a",
        group: "Edit HEAD",
        help: "Amend",
        available: always,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: head_message,
            on_submit: submit_amend,
        },
    },
    TransientAction {
        key: "w",
        group: "Edit HEAD",
        help: "Reword",
        available: always,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: head_message,
            on_submit: submit_reword,
        },
    },
    placeholder!("d", "Edit HEAD", "Reshelve", always),
    TransientAction {
        key: "f",
        group: "Edit",
        help: "Fixup",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_fixup),
    },
    TransientAction {
        key: "s",
        group: "Edit",
        help: "Squash",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_squash),
    },
    TransientAction {
        key: "A",
        group: "Edit",
        help: "Alter",
        available: has_target,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_alter,
        },
    },
    TransientAction {
        key: "n",
        group: "Edit",
        help: "Augment",
        available: has_target,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_augment,
        },
    },
    TransientAction {
        key: "W",
        group: "Edit",
        help: "Revise",
        available: has_target,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_revise,
        },
    },
    TransientAction {
        key: "F",
        group: "Edit and rebase",
        help: "Instant fixup",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_instant_fixup),
    },
    TransientAction {
        key: "S",
        group: "Edit and rebase",
        help: "Instant squash",
        available: has_target,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_instant_squash,
        },
    },
    placeholder!("R", "Edit and rebase", "Reword past", has_target),
];

fn run_extend(
    service: &dyn GitService,
    _target: &Option<String>,
    opts: &Options,
) -> Result<(), GitError> {
    extend(service, switches_from(opts))
}
