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

use crate::transient::{Command, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::IgnoreTarget;
use wagit_domain::service::prelude::*;

pub const UNIMPLEMENTED: u8 = 255;

/// The path under point, which magit offers as the pattern to ignore.
pub type Ctx = Option<String>;

fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
}

/// The pattern to offer, which magit takes from the file at point:
/// `magit-gitignore-read-pattern` defaults to `/<path>`, falling back to
/// `*.<ext>` when that exact path is not already among the existing
/// patterns.
///
/// wagit offers the leading-slash form and leaves the extension fallback
/// alone - magit only reaches for it when the path is *already* ignored,
/// which is the case where you would not be adding it.
fn pattern_at_point(_env: &dyn GitService, path: &Ctx) -> String {
    match path {
        Some(path) => format!("/{path}"),
        None => String::new(),
    }
}

macro_rules! ignore_row {
    ($key:literal, $help:literal, $target:expr) => {
        TransientAction {
            key: $key,
            group: "Gitignore",
            help: $help,
            available: always,
            enabled: always,
            command: Command::NeedsInput {
                prompt: "File or pattern to ignore",
                initial: pattern_at_point,
                on_submit: |service, _ctx, _opts, rule| {
                    // An empty answer abandons the row rather than writing
                    // a blank line into the ignore file.
                    if rule.is_empty() {
                        return Ok(());
                    }
                    service.add_ignore_rule(rule, $target)
                },
            },
        }
    };
    ($key:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: "Gitignore",
            help: $help,
            available: always,
            enabled: never,
            command: Command::Dispatch(UNIMPLEMENTED),
        }
    };
}

/// Magit's own descriptions, off each suffix's `:description`.
///
/// `s` and `g` are dimmed for reasons rather than for want of time: `s`
/// reads a *directory* to put the `.gitignore` in, and wagit has no
/// directory picker (its pickers enumerate refs, not paths); `g` writes to
/// the file named by `core.excludesFile`, which lives outside the
/// repository and changes what every clone on the machine ignores - a
/// blast radius wagit has kept away from everywhere else.
///
/// Magit computes `g`'s description from the config value
/// (`"privately for all repositories (%s)"`, or "core.excludesfile is not
/// set"); wagit names the variable instead, since it never reads it.
pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    ignore_row!(
        "t",
        "shared at toplevel (.gitignore)",
        IgnoreTarget::Toplevel
    ),
    ignore_row!("s", "shared in subdirectory (path/to/.gitignore)"),
    ignore_row!("p", "privately (.git/info/exclude)", IgnoreTarget::GitDir),
    ignore_row!("g", "privately for all repositories (core.excludesFile)"),
];
