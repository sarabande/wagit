//! `magit-run`, opened with `!`. Dumped at `transient-default-level 4`:
//!
//! ```text
//! [Run git subcommand]              [Run shell command]
//!   !  in repository root             s  in repository root
//!   p  in working directory           S  in working directory
//! [Launch]
//!   k gitk   a gitk --all   b gitk --branches   g git gui   m git mergetool --gui
//! ```
//!
//! **Only `!` runs, and the reasons differ row by row.**
//!
//! `p` "in working directory" is `magit-git-command`, which runs in the
//! directory the *buffer* is visiting rather than the repository root.
//! wagit has no such directory: a `Repository` is scoped to one worktree
//! and every command already runs in its root, so `p` and `!` would be the
//! same command wearing two keys. Listed, inert.
//!
//! `s`/`S` run a *shell* command. Magit hands those to a shell and lets
//! `with-editor` and its process buffer deal with whatever comes back;
//! wagit owns the terminal and has no shell in the loop, so an interactive
//! command would have nowhere to read from. The five `[Launch]` rows all
//! start GUI programs, which is answer enough in a terminal.
//!
//! **`!` is the escape hatch**, and the one place an arbitrary subcommand
//! runs - which is why `run_git_command` pins `GIT_SEQUENCE_EDITOR` as well
//! as `GIT_EDITOR`: `rebase -i` and `commit` are both reachable from here,
//! and either would otherwise launch `$EDITOR` inside the alternate screen.

use crate::transient::{Command, Options, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

/// Magit's run transient has no switches.
pub const SWITCHES: &[Switch] = &[];

pub type Ctx = ();

fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
}

fn submit(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    line: &str,
) -> Result<(), GitError> {
    service.run_git_command(line)
}

/// A row wagit has no way to run - see the module comment for which reason
/// applies to which.
macro_rules! unavailable {
    ($key:literal, $group:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: never,
            command: Command::Dispatch(255),
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "!",
        group: "Run git subcommand",
        help: "in repository root",
        available: always,
        enabled: always,
        // Magit prompts with "git " already typed, so what you enter is the
        // subcommand and its arguments - not the word "git" again.
        command: Command::NeedsInput {
            prompt: "git (enter to run, esc to cancel):",
            initial: crate::transient::no_prefill,
            on_submit: submit,
        },
    },
    unavailable!("p", "Run git subcommand", "in working directory"),
    unavailable!("s", "Run shell command", "in repository root"),
    unavailable!("S", "Run shell command", "in working directory"),
    unavailable!("k", "Launch", "gitk"),
    unavailable!("a", "Launch", "gitk --all"),
    unavailable!("b", "Launch", "gitk --branches"),
    unavailable!("g", "Launch", "git gui"),
    unavailable!("m", "Launch", "git mergetool --gui"),
];
