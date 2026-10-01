//! `i`, magit's `magit-gitignore`.
//!
//! Four rows and no switches. Magit's `[Skip worktree]` and
//! `[Assume unchanged]` groups are **absent, not dimmed**: every row in
//! them is `:level 7`, and Doom leaves `transient-default-level` at 4 - the
//! same reason `magit-status-jump`'s `t`/`i`/`a`/`w` are absent from
//! `jump_actions`.
//!
//! Each row reads one pattern, prefilled with the file at point the way
//! `magit-gitignore-read-pattern` does, and appends it to a different
//! file. Two run.

use crate::transient::{Command, Match, Step, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::IgnoreTarget;
use wagit_domain::service::prelude::*;

/// What the popup resolves when it opens.
#[derive(Clone, Default)]
pub struct Ctx {
    /// The path under point, which magit offers as the pattern to ignore.
    pub at_point: Option<String>,
    /// `core.excludesFile`. `g` writes to the file it names, and magit's
    /// `:inapt-if-not (##magit-get "core.excludesfile")` dims the row
    /// while it is unset - so this is the row's gate as well as its label.
    pub excludes_file: Option<String>,
}

fn always(_ctx: &Ctx) -> bool {
    true
}

/// `magit-gitignore-on-system`'s `:inapt-if-not`. The row writes outside
/// the repository, and this is what keeps that in the user's hands: until
/// they have pointed git at a file themselves, there is nowhere to write.
fn has_excludes_file(ctx: &Ctx) -> bool {
    ctx.excludes_file.is_some()
}

/// The subject `{}` in `g`'s label is filled from - magit's
/// `:description`, which is the configured path or, failing that, a phrase
/// saying so rather than the variable's name.
pub fn excludes_label(ctx: &Ctx) -> String {
    ctx.excludes_file
        .clone()
        .unwrap_or_else(|| "core.excludesfile is not set".to_string())
}

/// Which directory the rule is going into, from the answers so far: `i s`
/// reads one first, and the other three rows write at the worktree root.
fn directory_of(answers: &[String]) -> &str {
    answers.first().map(String::as_str).unwrap_or_default()
}

/// `magit--gitignore-patterns` - what every one of the four rows completes
/// over, computed for whichever file the rule is going into.
fn pattern_items(service: &dyn GitService, _ctx: &Ctx, answers: &[String]) -> Vec<String> {
    wagit_domain::gitignore::patterns_for(service, directory_of(answers))
}

/// `magit-gitignore-read-pattern`'s DEF - `/<path>` only when it is among
/// those candidates, then `*.<ext>`, then nothing. See
/// [`wagit_domain::gitignore::default_pattern`].
fn pattern_initial(service: &dyn GitService, ctx: &Ctx, answers: &[String]) -> String {
    let directory = directory_of(answers);
    let choices = wagit_domain::gitignore::patterns_for(service, directory);
    wagit_domain::gitignore::default_pattern(ctx.at_point.as_deref(), directory, &choices)
}

/// The pattern read, which all four rows share - magit declares it once as
/// `magit-gitignore-read-pattern` and every suffix calls it.
const PATTERN_STEP: Step<dyn GitService, Ctx> = Step {
    // `(magit-completing-read "File or pattern to ignore" choices nil 'any
    // nil nil default)` - REQUIRE-MATCH `'any`, so a pattern the list does
    // not hold is still a pattern, but an empty answer is not.
    require_match: Match::NonEmpty,
    prompt: "File or pattern to ignore",
    items: Some(pattern_items),
    initial: Some(pattern_initial),
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
};

macro_rules! ignore_row {
    ($key:literal, $help:literal, $target:expr) => {
        TransientAction {
            key: $key,
            group: "Gitignore",
            help: $help,
            available: always,
            enabled: always,
            command: Command::Steps {
                steps: &[PATTERN_STEP],
                on_submit: |service, _ctx, _opts, answers| {
                    // `Match::NonEmpty` already refuses a blank answer, so
                    // reaching here with one would be a bug rather than a
                    // choice - but writing a blank line into the ignore
                    // file is not worth risking on that.
                    let Some(rule) = answers.first().filter(|r| !r.is_empty()) else {
                        return Ok(());
                    };
                    service.add_ignore_rule(rule, $target)
                },
            },
        }
    };
}

/// `magit-gitignore-in-subdir`'s two reads, in magit's own order: the
/// directory first, because the pattern's default is computed relative to
/// it (`magit-gitignore-read-pattern dir`).
///
/// Magit reads the directory with `read-directory-name`, which browses
/// anywhere. wagit offers the repository's own directories instead, and
/// that is narrower than magit only in ways that cannot matter: the rule
/// is written to `<dir>/.gitignore` and then *staged*, so a directory
/// outside the worktree is not a different answer but a broken one. The
/// default is `read-directory-name`'s own - the directory holding the file
/// at point.
const SUBDIR_STEPS: &[Step<dyn GitService, Ctx>] = &[
    Step {
        require_match: Match::Free,
        prompt: "Limit rule to files in (enter to confirm, esc to cancel):",
        items: Some(|service, _ctx, _answers| service.list_directories().unwrap_or_default()),
        initial: Some(|_service, ctx: &Ctx, _answers| {
            let Some(path) = ctx.at_point.as_deref() else {
                return String::new();
            };
            match path.rsplit_once('/') {
                Some((dir, _)) => dir.to_string(),
                None => String::new(),
            }
        }),
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    PATTERN_STEP,
];

/// Magit's own descriptions, off each suffix's `:description`.
///
/// `g`'s carries a `{}`, filled from the popup's subject with the
/// configured path - which is what magit's `:description` computes, and
/// why the row names a file rather than a variable.
pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    ignore_row!(
        "t",
        "shared at toplevel (.gitignore)",
        IgnoreTarget::Toplevel
    ),
    TransientAction {
        key: "s",
        group: "Gitignore",
        help: "shared in subdirectory (path/to/.gitignore)",
        available: always,
        enabled: always,
        command: Command::Steps {
            steps: SUBDIR_STEPS,
            on_submit: |service, _ctx, _opts, answers| {
                let [directory, rule] = answers else {
                    unreachable!("SUBDIR_STEPS asks for exactly two")
                };
                if rule.is_empty() {
                    return Ok(());
                }
                service.add_ignore_rule(rule, IgnoreTarget::Subdir(directory))
            },
        },
    },
    ignore_row!("p", "privately (.git/info/exclude)", IgnoreTarget::GitDir),
    TransientAction {
        key: "g",
        group: "Gitignore",
        help: "privately for all repositories ({})",
        available: always,
        enabled: has_excludes_file,
        command: Command::Steps {
            steps: &[PATTERN_STEP],
            on_submit: |service, _ctx, _opts, answers| {
                let Some(rule) = answers.first().filter(|r| !r.is_empty()) else {
                    return Ok(());
                };
                service.add_ignore_rule(rule, IgnoreTarget::System)
            },
        },
    },
];
