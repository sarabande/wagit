//! `B`, magit's `magit-bisect`.
//!
//! Two mutually exclusive action groups over one piece of state, the same
//! shape `sequence_actions` has: magit wraps the opening half in
//! `:if-not magit-bisect-in-progress-p` and the moves in
//! `:if magit-bisect-in-progress-p`, so a session in progress replaces the
//! whole popup rather than adding to it. `Ctx` is that one predicate,
//! resolved when the popup opens.
//!
//! Rows magit hides at Doom's default verbosity, and so absent here:
//! `--term-old` and `--term-new` (both `:level 6`) and `m` "Mark"
//! (`:level 6`). `-p` is present because magit gates it on
//! `(magit-git-version>= "2.29")`, which any current git is far past -
//! the same version predicate the rebase popup's own `-p` taught.

use crate::transient::{Command, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::branch::checkout_candidates;
use wagit_domain::service::prelude::*;
use wagit_domain::service::{BisectOptions, BisectStep};

/// Whether `$GIT_DIR/BISECT_LOG` exists - `magit-bisect-in-progress-p`.
pub type Ctx = bool;

const UNIMPLEMENTED: u8 = 255;

/// The `[Arguments]` group lives *inside* magit's `:if-not
/// magit-bisect-in-progress-p` subgroup, so it is absent once a session is
/// under way - the switches belong to `start` and there is nothing left to
/// start. Resolved at open time, like the popup's action groups.
pub fn switches(in_progress: bool) -> &'static [Switch] {
    if in_progress { &[] } else { SWITCHES }
}

pub const SWITCHES: &[Switch] = &[
    Switch {
        key: "-n",
        label: "Don't checkout commits (--no-checkout)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-p",
        label: "Follow only first parent of a merge (--first-parent)",
        enabled: true,
        group: "Arguments",
    },
];

fn options_from(options: &crate::transient::Options) -> BisectOptions {
    BisectOptions {
        no_checkout: options.contains("-n"),
        first_parent: options.contains("-p"),
    }
}

fn idle(in_progress: &Ctx) -> bool {
    !*in_progress
}
fn bisecting(in_progress: &Ctx) -> bool {
    *in_progress
}
fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
}

/// `magit-bisect-start-read-args`: the bad revision first, then the good
/// one. Magit reads both with `magit-read-branch-or-commit`, and narrows
/// the second with `magit-read-other-branch-or-commit` so it cannot repeat
/// the first.
const START_STEPS: &[Step<dyn GitService>] = &[
    Step {
        prompt: "Start bisect with bad revision",
        items: Some(|service, _answers| checkout_candidates(service)),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
    Step {
        prompt: "Good revision",
        // Narrowed by the first answer, as `magit-read-other-branch-or-commit`
        // narrows its own.
        items: Some(|service, answers| {
            let bad = answers.first().cloned().unwrap_or_default();
            checkout_candidates(service)
                .into_iter()
                .filter(|candidate| *candidate != bad)
                .collect()
        }),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
];

macro_rules! step_row {
    ($key:literal, $help:literal, $step:expr) => {
        TransientAction {
            key: $key,
            group: "Actions",
            help: $help,
            available: bisecting,
            enabled: always,
            command: Command::Immediate(|service, _ctx, _opts| service.bisect_step($step)),
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "B",
        group: "Actions",
        help: "Start",
        available: idle,
        enabled: always,
        command: Command::Steps {
            steps: START_STEPS,
            on_submit: |service, _ctx, options, answers| {
                let bad = answers.first().map(String::as_str).unwrap_or_default();
                let good = answers.get(1).map(String::as_str).unwrap_or_default();
                if bad.is_empty() || good.is_empty() {
                    return Ok(());
                }
                service.bisect_start(bad, good, &options_from(options))
            },
        },
    },
    // `magit-bisect-run` hands a shell script to `git bisect run`. wagit
    // runs `git` directly and has no shell to hand it to - the same wall
    // the run popup's `s`/`S` rows describe.
    TransientAction {
        key: "s",
        group: "Actions",
        help: "Start script",
        available: idle,
        enabled: never,
        command: Command::Dispatch(UNIMPLEMENTED),
    },
    step_row!("B", "Bad", BisectStep::Bad),
    step_row!("g", "Good", BisectStep::Good),
    step_row!("k", "Skip", BisectStep::Skip),
    step_row!("r", "Reset", BisectStep::Reset),
    TransientAction {
        key: "s",
        group: "Actions",
        help: "Run script",
        available: bisecting,
        enabled: never,
        command: Command::Dispatch(UNIMPLEMENTED),
    },
];
