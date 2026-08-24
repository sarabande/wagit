//! `magit-rebase`, opened with `r`. Dumped at `transient-default-level 4`:
//!
//! ```text
//! [Arguments]                    :if-not in-progress
//!   -k Keep empty commits          -a Autosquash
//!   -r Rebase merges               -A Autostash
//!   -u Update branches             -i Interactive
//!   -d Use author date as …        -h Disable hooks
//!   -t Use current time as …
//! [Rebase {} onto]               :if-not in-progress
//!   p pushRemote   u upstream   e elsewhere
//! [Rebase]                       :if-not in-progress
//!   i interactively   m to modify a commit   f to autosquash
//!   s a subset        w to reword a commit
//!                     k to remove a commit
//! [Actions]                      :if in-progress
//!   r Continue   s Skip   e Edit   a Abort
//! ```
//!
//! **Three rows the layout dump shows are absent here, and magit is what
//! drops all three.** `-p` "Preserve merges" carries
//! `:if (magit-git-version< "2.33.0")`, which any current git is past;
//! `magit:--gpg-sign` and `magit:--signoff` are levels 5 and 6 against
//! Doom's default 4. None of the three is a wagit decision. (`-u` "Update
//! branches" is the mirror image - `:if (magit-git-version>= "2.38.0")`,
//! so it *is* shown here.)
//!
//! **`-i` is dimmed, and with it four of the six Rebase rows.** An
//! interactive rebase is a todo list in an editor, and wagit owns the
//! terminal - the wall `GIT_EDITOR=true` already describes. `i`, `m`, `w`
//! and `k` are all `magit-rebase-interactive` with a different todo
//! pre-filled, so they go the same way; `e` "Edit" in the Actions group is
//! `magit-rebase-edit`, which reopens that same todo list.
//!
//! What is left runs: rebasing onto the push remote, the upstream or
//! anywhere else, a subset (`--onto`), autosquash, and
//! continue/skip/abort. `GIT_SEQUENCE_EDITOR=true` is set on the rebases
//! that run because **`--autosquash` implies an interactive rebase in
//! git** - the todo list only needs accepting, and without it an autosquash
//! launches `$EDITOR` inside wagit's alternate screen.

use crate::transient::{Command, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::RebaseOptions;
use wagit_domain::service::prelude::*;

/// Whether a rebase is half-finished, which is the only thing the popup
/// needs to lay itself out. Resolved when it opens, as magit resolves
/// `:if-not magit-rebase-in-progress-p`.
pub type Ctx = bool;

fn idle(in_progress: &Ctx) -> bool {
    !*in_progress
}
fn running(in_progress: &Ctx) -> bool {
    *in_progress
}
fn never(_ctx: &Ctx) -> bool {
    false
}

const ARGUMENTS: &[Switch] = &[
    Switch {
        key: "-k",
        label: "Keep empty commits",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-r",
        label: "Rebase merges",
        enabled: false,
        group: "Arguments",
    },
    Switch {
        key: "-u",
        label: "Update branches",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-d",
        label: "Use author date as committer date",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-t",
        label: "Use current time as author date",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-a",
        label: "Autosquash",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-A",
        label: "Autostash",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-i",
        label: "Interactive",
        enabled: false,
        group: "Arguments",
    },
    Switch {
        key: "-h",
        label: "Disable hooks",
        enabled: true,
        group: "Arguments",
    },
];

/// `magit-rebase`'s prefix `:value '("--autostash")`.
pub const DEFAULTS: &[&str] = &["-A"];

/// The whole Arguments group is `:if-not magit-rebase-in-progress-p`, so
/// mid-rebase there are no switches at all - the same shape the merge and
/// sequencer popups take.
pub fn switches(in_progress: bool) -> &'static [Switch] {
    if in_progress { &[] } else { ARGUMENTS }
}

fn options_from<'a>(opts: &Options, onto: &'a str) -> RebaseOptions<'a> {
    RebaseOptions {
        keep_empty: opts.contains("-k"),
        update_refs: opts.contains("-u"),
        committer_date_is_author_date: opts.contains("-d"),
        ignore_date: opts.contains("-t"),
        autosquash: opts.contains("-a"),
        autostash: opts.contains("-A"),
        no_verify: opts.contains("-h"),
        onto,
    }
}

fn onto_push_remote(service: &dyn GitService, _ctx: &Ctx, opts: &Options) -> Result<(), GitError> {
    service.rebase(&options_from(opts, "@{push}"))
}

fn onto_upstream(service: &dyn GitService, _ctx: &Ctx, opts: &Options) -> Result<(), GitError> {
    service.rebase(&options_from(opts, "@{upstream}"))
}

fn branch_or_commit(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    wagit_domain::branch::checkout_candidates(service)
}

const ELSEWHERE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Rebase onto (enter to confirm, esc to cancel):",
    items: Some(branch_or_commit),
    initial: None,
    prompt_for: None,
    answered_by: None,
    choices: None,
}];

/// Magit's "a subset" reads the new base and then where to start replaying
/// from - `git rebase --onto NEWBASE START`.
const SUBSET_STEPS: &[Step<dyn GitService>] = &[
    Step {
        prompt: "Rebase subset onto (enter to confirm, esc to cancel):",
        items: Some(branch_or_commit),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
    Step {
        prompt: "Rebase commits after (enter to confirm, esc to cancel):",
        items: Some(branch_or_commit),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
];

const AUTOSQUASH_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Autosquash onto (enter to confirm, esc to cancel):",
    items: Some(branch_or_commit),
    initial: None,
    prompt_for: None,
    answered_by: None,
    choices: None,
}];

fn submit_elsewhere(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [onto] = answers else {
        unreachable!("ELSEWHERE_STEPS asks for exactly one")
    };
    service.rebase(&options_from(opts, onto))
}

fn submit_subset(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [newbase, start] = answers else {
        unreachable!("SUBSET_STEPS asks for exactly two")
    };
    service.rebase_subset(newbase, start, &options_from(opts, newbase))
}

fn submit_autosquash(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [target] = answers else {
        unreachable!("AUTOSQUASH_STEPS asks for exactly one")
    };
    service.rebase_autosquash(target)
}

fn resume(service: &dyn GitService, _ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    service.rebase_continue()
}
fn skip(service: &dyn GitService, _ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    service.rebase_skip()
}
fn abort(service: &dyn GitService, _ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    service.rebase_abort()
}

/// A row that is `magit-rebase-interactive` with a todo list pre-filled -
/// the editor wall, four times over.
macro_rules! interactive_row {
    ($key:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: "Rebase",
            help: $help,
            available: idle,
            enabled: never,
            command: Command::Dispatch(255),
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    // Magit heads this column "Rebase <branch> onto"; `{}` is the subject
    // the popup opens with, as the push and pull popups already do.
    TransientAction {
        key: "p",
        group: "Rebase {} onto",
        help: "pushRemote",
        available: idle,
        enabled: idle,
        command: Command::Immediate(onto_push_remote),
    },
    TransientAction {
        key: "u",
        group: "Rebase {} onto",
        help: "upstream",
        available: idle,
        enabled: idle,
        command: Command::Immediate(onto_upstream),
    },
    TransientAction {
        key: "e",
        group: "Rebase {} onto",
        help: "elsewhere",
        available: idle,
        enabled: idle,
        command: Command::Steps {
            steps: ELSEWHERE_STEPS,
            on_submit: submit_elsewhere,
        },
    },
    interactive_row!("i", "interactively"),
    TransientAction {
        key: "s",
        group: "Rebase",
        help: "a subset",
        available: idle,
        enabled: idle,
        command: Command::Steps {
            steps: SUBSET_STEPS,
            on_submit: submit_subset,
        },
    },
    interactive_row!("m", "to modify a commit"),
    interactive_row!("w", "to reword a commit"),
    interactive_row!("k", "to remove a commit"),
    // The one interactive-rebase row wagit *can* run: an autosquash needs
    // no decisions, so accepting the generated todo list is the whole of
    // the editor step.
    TransientAction {
        key: "f",
        group: "Rebase",
        help: "to autosquash",
        available: idle,
        enabled: idle,
        command: Command::Steps {
            steps: AUTOSQUASH_STEPS,
            on_submit: submit_autosquash,
        },
    },
    TransientAction {
        key: "r",
        group: "Actions",
        help: "Continue",
        available: running,
        enabled: running,
        command: Command::Immediate(resume),
    },
    TransientAction {
        key: "s",
        group: "Actions",
        help: "Skip",
        available: running,
        enabled: running,
        command: Command::Immediate(skip),
    },
    // `magit-rebase-edit` reopens the todo list, so it goes the way of the
    // other interactive rows.
    TransientAction {
        key: "e",
        group: "Actions",
        help: "Edit",
        available: running,
        enabled: never,
        command: Command::Dispatch(255),
    },
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Abort",
        available: running,
        enabled: running,
        command: Command::Immediate(abort),
    },
];
