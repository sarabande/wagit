//! `w`, magit's `magit-am` - and `magit-patch-apply`, the nested prefix
//! its `a` row opens.
//!
//! **A patch-applying sequence swaps the rows**, the `A`/`V` shape again:
//! the `[Arguments]` and `[Apply]` groups carry
//! `:if-not magit-am-in-progress-p` and `[Actions]` carries `:if`, so `w`
//! and `a` mean different things depending on the state — `w` is "apply
//! patches" idle and "Continue" mid-sequence. `magit-am-in-progress-p` is
//! `$GIT_DIR/rebase-apply/applying` existing.
//!
//! `-3 --3way` starts **on**: the prefix carries `:value '("--3way")`.
//! `--gpg-sign` and `--signoff` are levels 5 and 6, hidden by Doom - the
//! same pair already absent from cherry-pick and revert.
//!
//! Every path here is read as free text. Magit uses `read-file-name`;
//! wagit's line editor is the same primitive minus the completion, which
//! is the call already made for `--sort=`, `magit-init`'s directory,
//! `magit-clone`'s `[p]` answer and `magit-subtree`'s `--prefix=`. A
//! *picker* would not help: a patch to apply usually lives outside the
//! repository, so there is no list to enumerate.
//!
//! One switch diverges knowingly. `-p` is `:allow-empty t` in magit, which
//! is transient's opt-out of "an empty answer unsets it" - so magit can
//! hold a bare `-p`. wagit's `Options` unsets on empty everywhere, and a
//! bare `-p` is not something git accepts anyway (`-p<n>` wants a number),
//! so the flag is treated as an ordinary value option.

use crate::transient::{Command, Match, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::{AmArgs, ApplyArgs};

/// `a` opens `magit-patch-apply`, a prefix of its own.
pub const OPEN_APPLY: u8 = 1;
/// `w`'s Continue, which refuses over unstaged changes and so is the
/// session's to run.
pub const CONTINUE: u8 = 2;

/// Whether a patch-applying sequence is unresolved.
pub type Ctx = bool;

fn idle(ctx: &Ctx) -> bool {
    !*ctx
}
fn applying(ctx: &Ctx) -> bool {
    *ctx
}

macro_rules! live {
    ($key:literal, $label:literal) => {
        Switch {
            key: $key,
            label: $label,
            enabled: true,
            group: "Arguments",
        }
    };
}

/// The switches vanish mid-sequence with the group that holds them.
pub fn switches(in_progress: bool) -> &'static [Switch] {
    if in_progress { &[] } else { IDLE_SWITCHES }
}

const IDLE_SWITCHES: &[Switch] = &[
    live!("-3", "Fall back on 3way merge (--3way)"),
    live!("-p", "Remove leading slashes from paths (-p)"),
    live!("-c", "Remove text before scissors line (--scissors)"),
    live!("-k", "Inhibit removal of email cruft (--keep)"),
    live!("-b", "Limit removal of email cruft (--keep-non-patch)"),
    live!(
        "-d",
        "Use author date as committer date (--committer-date-is-author-date)"
    ),
    live!("-t", "Use current time as author date (--ignore-date)"),
];

pub const VALUE_OPTIONS: &[&str] = &["-p"];
/// `magit-am`'s prefix carries `:value '("--3way")`.
pub const DEFAULTS: &[&str] = &["-3"];

pub fn args_from(options: &crate::transient::Options) -> AmArgs {
    AmArgs {
        three_way: options.contains("-3"),
        strip: options.value("-p").map(str::to_string),
        scissors: options.contains("-c"),
        keep: options.contains("-k"),
        keep_non_patch: options.contains("-b"),
        committer_date_is_author_date: options.contains("-d"),
        ignore_date: options.contains("-t"),
    }
}

const fn path_step<C>(prompt: &'static str) -> Step<dyn GitService, C> {
    Step {
        require_match: Match::Free,
        prompt,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
        items: None,
        initial: None,
    }
}

const MAILDIR_STEPS: &[Step<dyn GitService, Ctx>] = &[path_step("Apply mbox or Maildir")];
const PATCHES_STEPS: &[Step<dyn GitService, Ctx>] = &[path_step("Apply patch")];

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "m",
        group: "Apply",
        help: "maildir",
        available: idle,
        enabled: idle,
        command: Command::Steps {
            steps: MAILDIR_STEPS,
            on_submit: |service, _ctx, options, answers| {
                let Some(path) = answers.first().filter(|p| !p.is_empty()) else {
                    return Ok(());
                };
                // A maildir is one directory, and magit passes it without
                // the `--` its patch-file form uses.
                service.am_apply(&args_from(options), false, &[path])
            },
        },
    },
    TransientAction {
        key: "w",
        group: "Apply",
        help: "patches",
        available: idle,
        enabled: idle,
        command: Command::Steps {
            steps: PATCHES_STEPS,
            on_submit: |service, _ctx, options, answers| {
                let Some(path) = answers.first().filter(|p| !p.is_empty()) else {
                    return Ok(());
                };
                service.am_apply(&args_from(options), true, &[path])
            },
        },
    },
    TransientAction {
        key: "a",
        group: "Apply",
        help: "plain patch",
        available: idle,
        enabled: idle,
        command: Command::Dispatch(OPEN_APPLY),
    },
    TransientAction {
        key: "w",
        group: "Actions",
        help: "Continue",
        available: applying,
        enabled: applying,
        command: Command::Dispatch(CONTINUE),
    },
    TransientAction {
        key: "s",
        group: "Actions",
        help: "Skip",
        available: applying,
        enabled: applying,
        command: Command::Immediate(|service, _ctx, _options| service.am_step("--skip")),
    },
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Abort",
        available: applying,
        enabled: applying,
        command: Command::Immediate(|service, _ctx, _options| service.am_step("--abort")),
    },
];

/// `magit-patch-apply`, the prefix `w a` (and `W a`) opens.
pub type ApplyCtx = ();

fn apply_always(_ctx: &ApplyCtx) -> bool {
    true
}

pub const APPLY_SWITCHES: &[Switch] = &[
    Switch {
        key: "-i",
        label: "Also apply to index (--index)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-c",
        label: "Only apply to index (--cached)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-3",
        label: "Fall back on 3way merge (--3way)",
        enabled: true,
        group: "Arguments",
    },
];

pub fn apply_args_from(options: &crate::transient::Options) -> ApplyArgs {
    ApplyArgs {
        index: options.contains("-i"),
        cached: options.contains("-c"),
        three_way: options.contains("-3"),
    }
}

const APPLY_STEPS: &[Step<dyn GitService, ApplyCtx>] = &[path_step("Apply patch")];

pub const APPLY_ACTIONS: &[TransientAction<dyn GitService, ApplyCtx, GitError>] =
    &[TransientAction {
        key: "a",
        group: "Actions",
        help: "Apply patch",
        available: apply_always,
        enabled: apply_always,
        command: Command::Steps {
            steps: APPLY_STEPS,
            on_submit: |service, _ctx, options, answers| {
                let Some(file) = answers.first().filter(|f| !f.is_empty()) else {
                    return Ok(());
                };
                service.apply_patch(&apply_args_from(options), file)
            },
        },
    }];
