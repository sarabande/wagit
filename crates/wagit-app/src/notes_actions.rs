//! `T`, magit's `magit-notes`.
//!
//! **Five of the popup's seven groups are gated on whether a notes-ref
//! merge is unresolved**, the `A`/`V` sequencer shape again: four carry
//! `:if-not magit-notes-merging-p` and the last `:if`, so a merge under
//! way *replaces* the popup's rows rather than adding to them. The two
//! `[Configure …]` groups carry no predicate and are always shown.
//! `magit-notes-merging-p` is a **non-empty** `$GIT_DIR/NOTES_MERGE_WORKTREE`,
//! not merely an existing one.
//!
//! Because `Switch` carries no availability predicate, the switches are a
//! function of that state rather than a constant - the same shape
//! `bisect_actions::switches` uses.
//!
//! What runs: `r` Remove, `m` Merge, `p` Prune, and mid-merge `c` Commit
//! and `a` Abort. What does not:
//!
//! - **`T` Edit** is `git notes edit`, which exists to open an editor. Its
//!   whole content is what you type there, and wagit owns the terminal and
//!   cannot hand it to a child - the wall `GIT_EDITOR=true` already
//!   describes. Every other row goes through `magit-run-git-with-editor`
//!   too, but only this one actually needs the editor.
//!
//! The four `[Configure …]` rows are `magit--git-variable` infixes, and
//! they run: each opens an editor holding the variable's current value and
//! writes it back, with the two global rows reading and writing
//! `--global`. Magit labels them by their variable name with the value
//! appended; wagit names the variable alone, its row labels being static
//! text.
//!
//! Each is `Command::DispatchSteps`, not `Steps` - a `magit--git-variable`
//! is a transient *infix*, and `transient.el`'s own
//! `transient--make-predicate-map` sends every infix whose suffix leaves
//! `:transient` unbound (every subclass of `magit--git-variable` does) to
//! `transient--do-stay`, so the popup stays open after writing one, and a
//! second press re-reads what it just wrote.

use crate::transient::{Command, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::NotesArgs;

/// `p` hands a tag back rather than running: a dry run ends by *showing*
/// the process buffer (`magit-notes-prune` calls `magit-process-buffer`
/// when `--dry-run` is given), and switching buffers is the session's
/// business, not a worker's.
pub const PRUNE: u8 = 1;
pub const VAR_NOTES_REF: u8 = 2;
pub const VAR_DISPLAY_REF: u8 = 3;
pub const VAR_NOTES_REF_GLOBAL: u8 = 4;
pub const VAR_DISPLAY_REF_GLOBAL: u8 = 5;
pub const UNIMPLEMENTED: u8 = 255;

/// The variable name and whether it writes `--global`, for a tag one of
/// this module's rows dispatches. Consulted by `App::dispatch_from_modal`
/// rather than closed over in an `on_submit`, which is what lets the write
/// leave the popup open - see the module docs.
pub fn variable_for(tag: u8) -> Option<(&'static str, bool)> {
    Some(match tag {
        VAR_NOTES_REF => ("core.notesRef", false),
        VAR_DISPLAY_REF => ("notes.displayRef", false),
        VAR_NOTES_REF_GLOBAL => ("core.notesRef", true),
        VAR_DISPLAY_REF_GLOBAL => ("notes.displayRef", true),
        _ => return None,
    })
}

/// Whether a notes-ref merge is unresolved, resolved when the popup opens.
pub type Ctx = bool;

fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
}
fn idle(ctx: &Ctx) -> bool {
    !*ctx
}
fn merging(ctx: &Ctx) -> bool {
    *ctx
}

/// `-s`'s key is its `:shortarg`: `magit-notes:--strategy` sets no
/// `:key`, and transient falls back to the short argument. A layout dump
/// prints that column blank, as it does for the tag popup's `-u`.
pub const STRATEGIES: &[&str] = &["manual", "ours", "theirs", "union", "cat_sort_uniq"];

pub const CHOICE_OPTIONS: &[(&str, &[&str])] = &[("-s", STRATEGIES)];
pub const VALUE_OPTIONS: &[&str] = &["-r"];

/// The switches, which vanish mid-merge along with the groups that hold
/// them. Each group's heading is magit's own, and says which row it is
/// for.
pub fn switches(merging: bool) -> &'static [Switch] {
    if merging { &[] } else { IDLE_SWITCHES }
}

const IDLE_SWITCHES: &[Switch] = &[
    Switch {
        key: "-n",
        label: "Dry run (--dry-run)",
        enabled: true,
        group: "Arguments for prune",
    },
    Switch {
        key: "-r",
        label: "Manipulate ref (--ref=)",
        enabled: true,
        group: "Arguments for edit and remove",
    },
    Switch {
        key: "-s",
        label: "Merge strategy (--strategy=)",
        enabled: true,
        group: "Arguments for merge",
    },
];

pub fn args_from(options: &crate::transient::Options) -> NotesArgs {
    NotesArgs {
        notes_ref: options.value("-r").map(str::to_string),
        strategy: options.value("-s").map(str::to_string),
        dry_run: options.contains("-n"),
    }
}

/// `magit-notes-read-args`' first half: the commit to act on. Magit reads
/// a branch or commit, defaulting to the one at point.
const REMOVE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Remove notes",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: Some(|service, _answers| wagit_domain::branch::checkout_candidates(service)),
    initial: None,
}];

/// `magit-notes-merge` reads a plain string (`magit-read-string-ns`), not
/// a completion - the ref being merged need not exist locally.
const MERGE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Merge reference",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: None,
    initial: None,
}];

/// A `magit--git-variable` row. Magit labels each by its variable name and
/// prompts `Set local core.notesRef` / `Set global …`; wagit's label is the
/// name (with `(global)` where magit says so in its group heading instead),
/// and the editor opens holding whatever the variable already says.
///
/// The two global rows read the *global* config specifically:
/// `config_string` consults the whole cascade, which would show a
/// repository-local value about to be overwritten globally.
macro_rules! variable {
    ($key:literal, $group:literal, $help:literal, $name:literal, $global:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: always,
            command: Command::DispatchSteps {
                tag: $tag,
                steps: {
                    const STEPS: &[Step<dyn GitService>] = &[Step {
                        prompt: "Set variable (empty to unset)",
                        items: None,
                        initial: Some(|service, _| {
                            if $global {
                                service.config_global($name).unwrap_or_default()
                            } else {
                                service.config_string($name).unwrap_or_default()
                            }
                        }),
                        prompt_for: None,
                        answered_by: None,
                        choices: None,
                    }];
                    STEPS
                },
            },
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    variable!(
        "c",
        "Configure local settings",
        "core.notesRef",
        "core.notesRef",
        false,
        VAR_NOTES_REF
    ),
    variable!(
        "d",
        "Configure local settings",
        "notes.displayRef",
        "notes.displayRef",
        false,
        VAR_DISPLAY_REF
    ),
    variable!(
        "C",
        "Configure global settings",
        "core.notesRef (global)",
        "core.notesRef",
        true,
        VAR_NOTES_REF_GLOBAL
    ),
    variable!(
        "D",
        "Configure global settings",
        "notes.displayRef (global)",
        "notes.displayRef",
        true,
        VAR_DISPLAY_REF_GLOBAL
    ),
    TransientAction {
        key: "T",
        group: "Actions",
        help: "Edit",
        available: idle,
        // `git notes edit` exists to open an editor, and its whole content
        // is what you would type there.
        enabled: never,
        command: Command::Dispatch(UNIMPLEMENTED),
    },
    TransientAction {
        key: "r",
        group: "Actions",
        help: "Remove",
        available: idle,
        enabled: idle,
        command: Command::Steps {
            steps: REMOVE_STEPS,
            on_submit: |service, _ctx, options, answers| {
                let Some(commit) = answers.first().filter(|c| !c.is_empty()) else {
                    return Ok(());
                };
                service.notes_remove(commit, &args_from(options))
            },
        },
    },
    TransientAction {
        key: "m",
        group: "Actions",
        help: "Merge",
        available: idle,
        enabled: idle,
        command: Command::Steps {
            steps: MERGE_STEPS,
            on_submit: |service, _ctx, options, answers| {
                let Some(reference) = answers.first().filter(|r| !r.is_empty()) else {
                    return Ok(());
                };
                service.notes_merge(reference, &args_from(options))
            },
        },
    },
    TransientAction {
        key: "p",
        group: "Actions",
        help: "Prune",
        available: idle,
        enabled: idle,
        command: Command::Dispatch(PRUNE),
    },
    TransientAction {
        key: "c",
        group: "Actions",
        help: "Commit merge",
        available: merging,
        enabled: merging,
        command: Command::Immediate(|service, _ctx, _options| service.notes_merge_finish(false)),
    },
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Abort merge",
        available: merging,
        enabled: merging,
        command: Command::Immediate(|service, _ctx, _options| service.notes_merge_finish(true)),
    },
];
