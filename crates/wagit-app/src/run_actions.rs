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
//! **Every row here runs.**
//!
//! `p`/`S` "in working directory" are `magit-git-command` and
//! `magit-shell-command`, which run in `default-directory` where `!`/`s`
//! run in `magit-toplevel`. **Those are the same directory in every magit
//! buffer** - checked with a real `magit-status-setup-buffer` opened from a
//! *subdirectory*, which is the only way they could differ, and
//! `default-directory` still came back normalised to the toplevel. The
//! split exists for `magit-file-dispatch` invoked from a file-visiting
//! buffer, which wagit has none of. So both keys run, and both run where
//! magit's do; leaving `p`/`S` dim would have been the divergence.
//!
//! `s`/`S` were dim for a reason that turned out to be a misreading:
//! "wagit owns the terminal and has no shell in the loop, so an
//! interactive command would have nowhere to read from". But
//! `magit--shell-command` is `magit-start-process` followed by
//! `magit-process-buffer` - **asynchronous, output captured, then shown**.
//! Magit's own shell command cannot read from a terminal either. So these
//! are `!`'s shape, not an editor row's, and `run_shell_command` closes
//! stdin rather than inheriting it.
//!
//! **The `[Launch]` rows run.** They were dim for starting
//! GUI programs, "which is answer enough in a terminal" - but magit starts
//! them from a terminal Emacs too, and does it with
//! `(magit-process-file <program> nil 0 <args>)`: output discarded, no
//! wait. A detached child does not want wagit's screen, so there is no
//! wall here, only a program that may or may not be installed - which
//! magit leaves to `spawn` to report, as this does.
//!
//! **`m` runs too, and it is the one `[Launch]` row that is not a
//! detached spawn.** `magit-git-mergetool` reads an unmerged file and runs
//! `magit-run-git-async "mergetool" "--gui" args "--" file`, and `git
//! mergetool` prompts on the terminal even with `--gui` while the
//! configured tool may itself be terminal-based - so it goes out through
//! the **editor slot**, not as a spawn. It was `Command::Terminal` until
//! #155 gave it a settings group to open under a prefix argument; the row
//! is `Command::Dispatch` now and the handler chooses, but the job still
//! takes the screen (`start_job(.., true)`).
//!
//! Its seven-row `["Settings"]` group is **built** (#155) and opens under
//! a prefix argument - see `crate::mergetool_actions`. It read
//! "unreachable, not unported" here until 2026-09-14, which had stopped
//! being true: #123 gave wagit a prefix argument and #124 made it arm
//! inside an open popup.
//!
//!
//! **These rows are the escape hatch**, and the one place an arbitrary
//! command runs - which is why both runners pin `GIT_SEQUENCE_EDITOR` as
//! well as `GIT_EDITOR`: `rebase -i` and `commit` are reachable from all
//! four, and either would otherwise launch `$EDITOR` inside the alternate
//! screen.

use crate::transient::{Command, Options, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

/// Magit's run transient has no switches.
pub const SWITCHES: &[Switch] = &[];

/// Whether the repository has an unresolved conflict, which is all `! m`
/// needs to know.
///
/// Resolved when the popup opens rather than per keypress: magit reaches
/// its `user-error` at *read* time, one keypress later, and the answer
/// cannot change while a modal is up.
#[derive(Clone, Copy, Default)]
pub struct Ctx {
    pub unmerged: bool,
}

fn always(_ctx: &Ctx) -> bool {
    true
}

fn submit(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    line: &str,
) -> Result<(), GitError> {
    service.run_git_command(line)
}

fn submit_shell(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    line: &str,
) -> Result<(), GitError> {
    service.run_shell_command(line)
}

/// The two git rows, which differ only by the key and the directory magit
/// would run them in - and that directory is the same one here.
macro_rules! git_command_row {
    ($key:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: "Run git subcommand",
            help: $help,
            available: always,
            enabled: always,
            // Magit prompts with "git " already typed, so what you enter is
            // the subcommand and its arguments - not the word "git" again.
            command: Command::NeedsInput {
                prompt: "git (enter to run, esc to cancel):",
                initial: crate::transient::no_prefill,
                on_submit: submit,
            },
        }
    };
}

/// The two shell rows, `magit-read-shell-command` with no initial input -
/// what you type is the whole command, git or not.
macro_rules! shell_command_row {
    ($key:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: "Run shell command",
            help: $help,
            available: always,
            enabled: always,
            command: Command::NeedsInput {
                prompt: "Async shell command (enter to run, esc to cancel):",
                initial: crate::transient::no_prefill,
                on_submit: submit_shell,
            },
        }
    };
}

/// A `[Launch]` row: spawn a windowed program and return, which is
/// `(magit-process-file <program> nil 0 <args>)` - output discarded, no
/// wait. `git gui` goes through the same path rather than `run_git_command`
/// because magit uses `(magit-process-git 0 "gui")`, the same detached
/// destination, and not its own runner.
macro_rules! launch_row {
    ($key:literal, $help:literal, $program:literal, $args:expr) => {
        TransientAction {
            key: $key,
            group: "Launch",
            help: $help,
            available: always,
            enabled: always,
            command: Command::Immediate(|service, _ctx, _opts| {
                service.launch_detached($program, $args)
            }),
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    git_command_row!("!", "in repository root"),
    git_command_row!("p", "in working directory"),
    shell_command_row!("s", "in repository root"),
    shell_command_row!("S", "in working directory"),
    launch_row!("k", "gitk", "gitk", &[]),
    launch_row!("a", "gitk --all", "gitk", &["--all"]),
    launch_row!("b", "gitk --branches", "gitk", &["--branches"]),
    launch_row!("g", "git gui", "git", &["gui"]),
    TransientAction {
        key: "m",
        group: "Launch",
        help: "git mergetool --gui",
        // `magit-read-unmerged-file` raises `user-error "There are no
        // unresolved conflicts"` before prompting, so a repository with
        // nothing unmerged cannot reach the tool. wagit says that by
        // making the row unavailable rather than by opening a picker with
        // no candidates.
        available: has_unmerged,
        enabled: always,
        // The **only** `[Launch]` row that is not a detached spawn. Its
        // four neighbours are `magit-process-file <program> nil 0 <args>`
        // - output discarded, no wait - where this one is
        // `magit-run-git-async "mergetool" "--gui" args "--" file`, and
        // `git mergetool` prompts on the terminal even with `--gui`
        // ("Hit return to start merge resolution tool"), with a
        // configured tool that may itself be terminal-based. So the job
        // goes out through the editor slot, which gives wagit's screen up
        // around it - `prompt_confirm`'s `start_job(.., true)`, since the
        // row itself now only decides *which* of two things to do.
        //
        // **Under a prefix argument this opens the `["Settings"]` group
        // instead** (#155). `(if (and (not (eq transient-current-command
        // 'magit-git-mergetool)) current-prefix-arg) (list nil nil t)
        // (list (magit-read-unmerged-file "Resolve") ...))` -
        // magit-extras.el:62. The decision is made *at press time*, where
        // the flag is still live, so this needs none of the
        // sequence-carried prefix `C -s` and `o k` do.
        //
        // The first conjunct is why only this row can open the group: `m`
        // pressed *inside* it invokes the tool rather than reopening it,
        // which wagit reproduces structurally by giving that table its own
        // `m` row.
        command: Command::Dispatch(OPEN_MERGETOOL),
    },
];

/// `magit-read-unmerged-file "Resolve"`, as a bare prompt now that the
/// row decides between this and the settings group first.
///
/// `REQUIRE-MATCH` is `t`: the answer has to be one of the unmerged
/// paths, which #42's rule makes the picker's own declaration.
pub(crate) const RESOLVE_STEPS: &[crate::transient::Step<
    dyn GitService,
    crate::modal::PromptCtx,
>] = &[crate::transient::Step {
    require_match: crate::transient::Match::Exact,
    prompt: "Resolve (enter to confirm, esc to cancel):",
    items: Some(|service, _ctx, _answers| unmerged(service)),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `! m`, which either opens the settings group or reads a file and
/// invokes the tool - see the row.
pub const OPEN_MERGETOOL: u8 = 40;

fn unmerged(service: &dyn GitService) -> Vec<String> {
    service.unmerged_files().unwrap_or_default()
}

/// **A gate where magit prompts and then errors.**
/// `magit-read-unmerged-file` raises `user-error "There are no unresolved
/// conflicts"` before offering anything, so magit lists the row and
/// refuses on the keypress. wagit answers the same question one keypress
/// earlier by not offering the row.
///
/// That is this codebase's established simplification rather than a new
/// call - the stash popup's `a`/`p`/`b`/`B` are `available: has_target`
/// for the same reason, offering a row only when there is something for
/// it to act on instead of prompting and refusing.
fn has_unmerged(ctx: &Ctx) -> bool {
    ctx.unmerged
}
