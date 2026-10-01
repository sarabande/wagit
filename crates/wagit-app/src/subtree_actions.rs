//! `O`, magit's `magit-subtree` - and the two prefixes it opens.
//!
//! Three popups rather than one: `O` itself has no switches and two rows,
//! each opening a further prefix (`magit-subtree-import`,
//! `magit-subtree-export`) with its own arguments. That nesting is magit's,
//! and wagit already reaches popups from popups the way `?` does.
//!
//! **`--prefix=` is not an ordinary switch.** `magit-subtree-arguments`
//! strips it out of the argument list and `magit-git-subtree` passes it
//! separately, right after the subcommand - and every row needs one, so
//! `magit-subtree-prefix` prompts for it (with the row's own wording) when
//! the switch is unset. That is `Step::answered_by`: the switch *replaces*
//! the question rather than seeding it.
//!
//! Several keys come from `:shortarg` rather than a `:key` - `-P`, `-m`
//! and `-b` - which is why a layout dump prints those columns blank, as it
//! does for the tag popup's `-u`.

use crate::transient::{Command, Match, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::SubtreeArgs;

/// `O`'s two rows, which open the other two popups.
pub const OPEN_IMPORT: u8 = 1;
pub const OPEN_EXPORT: u8 = 2;

pub type Ctx = ();

fn always(_ctx: &Ctx) -> bool {
    true
}

pub const ROOT_ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "i",
        group: "Subtree actions",
        help: "Import",
        available: always,
        enabled: always,
        command: Command::Dispatch(OPEN_IMPORT),
    },
    TransientAction {
        key: "e",
        group: "Subtree actions",
        help: "Export",
        available: always,
        enabled: always,
        command: Command::Dispatch(OPEN_EXPORT),
    },
];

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

pub const IMPORT_SWITCHES: &[Switch] = &[
    live!("-P", "Prefix (--prefix=)"),
    live!("-m", "Message (--message=)"),
    live!("-s", "Squash (--squash)"),
];

pub const EXPORT_SWITCHES: &[Switch] = &[
    live!("-P", "Prefix (--prefix=)"),
    live!("-a", "Annotate (--annotate=)"),
    live!("-b", "Branch (--branch=)"),
    live!("-o", "Onto (--onto=)"),
    live!("-i", "Ignore joins (--ignore-joins)"),
    live!("-j", "Rejoin (--rejoin)"),
];

pub const IMPORT_VALUE_OPTIONS: &[&str] = &["-P", "-m"];
pub const EXPORT_VALUE_OPTIONS: &[&str] = &["-P", "-a", "-b", "-o"];

/// Everything but `--prefix=`, which the row passes separately.
pub fn args_from(options: &crate::transient::Options) -> SubtreeArgs {
    SubtreeArgs {
        message: options.value("-m").map(str::to_string),
        squash: options.contains("-s"),
        annotate: options.value("-a").map(str::to_string),
        branch: options.value("-b").map(str::to_string),
        onto: options.value("-o").map(str::to_string),
        ignore_joins: options.contains("-i"),
        rejoin: options.contains("-j"),
    }
}

/// `magit-read-remote-or-url`: the remotes, plus the three url prefixes
/// magit offers to type over.
fn remotes_or_urls<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    let mut out = service.list_remotes().unwrap_or_default();
    out.extend([
        "https://".to_string(),
        "git://".to_string(),
        "git@".to_string(),
    ]);
    out
}

/// `magit-read-refspec`: every ref the chosen remote advertises, which is
/// `git ls-remote`. The remote is the answer to the step before this one.
fn refs_of_remote<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> Vec<String> {
    let Some(remote) = answers.last() else {
        return Vec::new();
    };
    service.remote_refs(remote).unwrap_or_default()
}

/// The prefix step, which each row words differently and which
/// `--prefix=` answers outright when it is set.
const fn prefix_step<C>(prompt: &'static str) -> Step<dyn GitService, C> {
    Step {
        require_match: Match::Free,
        prompt,
        prompt_for: None,
        answered_by: Some("-P"),
        answered_by_ctx: None,
        choices: None,
        items: None,
        initial: None,
    }
}

const fn text_step<C>(prompt: &'static str) -> Step<dyn GitService, C> {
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

const fn picker_step<C>(
    prompt: &'static str,
    items: crate::transient::ItemsFn<dyn GitService, C>,
) -> Step<dyn GitService, C> {
    Step {
        require_match: Match::NonEmpty,
        prompt,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
        items: Some(items),
        initial: None,
    }
}

const ADD_STEPS: &[Step<dyn GitService, Ctx>] = &[
    prefix_step("Add subtree"),
    picker_step("From repository", remotes_or_urls),
    picker_step("Ref", refs_of_remote),
];
const ADD_COMMIT_STEPS: &[Step<dyn GitService, Ctx>] =
    &[prefix_step("Add subtree"), text_step("Commit")];
const MERGE_STEPS: &[Step<dyn GitService, Ctx>] =
    &[prefix_step("Merge into subtree"), text_step("Commit")];
const PULL_STEPS: &[Step<dyn GitService, Ctx>] = &[
    prefix_step("Pull into subtree"),
    picker_step("From repository", remotes_or_urls),
    picker_step("Ref", refs_of_remote),
];
const PUSH_STEPS: &[Step<dyn GitService, Ctx>] = &[
    prefix_step("Push subtree"),
    picker_step("To repository", remotes_or_urls),
    text_step("To reference"),
];
const SPLIT_STEPS: &[Step<dyn GitService, Ctx>] =
    &[prefix_step("Split subtree"), text_step("Commit")];

/// The prefix and the row's operands, or `None` when any of them is empty.
fn parts(answers: &[String], count: usize) -> Option<(&str, Vec<&str>)> {
    if answers.len() < count + 1 || answers.iter().any(|a| a.is_empty()) {
        return None;
    }
    Some((
        answers[0].as_str(),
        answers[1..].iter().map(String::as_str).collect(),
    ))
}

macro_rules! subtree_row {
    ($key:literal, $group:literal, $help:literal, $steps:expr, $sub:literal, $operands:literal) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: always,
            command: Command::Steps {
                steps: $steps,
                on_submit: |service, _ctx, options, answers| {
                    let Some((prefix, trailing)) = parts(answers, $operands) else {
                        return Ok(());
                    };
                    service.subtree($sub, prefix, &args_from(options), &trailing)
                },
            },
        }
    };
}

pub const IMPORT_ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    subtree_row!("a", "Subtree import actions", "Add", ADD_STEPS, "add", 2),
    subtree_row!(
        "c",
        "Subtree import actions",
        "Add commit",
        ADD_COMMIT_STEPS,
        "add",
        1
    ),
    subtree_row!(
        "m",
        "Subtree import actions",
        "Merge",
        MERGE_STEPS,
        "merge",
        1
    ),
    subtree_row!("f", "Subtree import actions", "Pull", PULL_STEPS, "pull", 2),
];

pub const EXPORT_ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    subtree_row!("p", "Subtree export actions", "Push", PUSH_STEPS, "push", 2),
    subtree_row!(
        "s",
        "Subtree export actions",
        "Split",
        SPLIT_STEPS,
        "split",
        1
    ),
];
