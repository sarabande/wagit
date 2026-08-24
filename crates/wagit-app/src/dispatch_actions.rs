//! The magit-dispatch (`?`) popup's 28 rows, ported verbatim (key, label,
//! ordering) from a real Magit's own dispatch buffer - see the design doc's
//! captured dump. `Command::Dispatch` tags are read back by
//! `App::handle_modal_key`'s `Outcome::Dispatch` arm to swap in the popup
//! the row names (Commit/Push/Stash/Log); everything else is a real Magit
//! row wagit doesn't implement yet, greyed and inert.

use crate::transient::{Command, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

pub const OPEN_COMMIT: u8 = 0;
pub const OPEN_PUSH: u8 = 1;
pub const OPEN_STASH: u8 = 2;
pub const OPEN_LOG_MENU: u8 = 3;
pub const OPEN_BRANCH: u8 = 4;
pub const OPEN_FETCH: u8 = 5;
pub const OPEN_PULL: u8 = 6;
pub const OPEN_MERGE: u8 = 7;
pub const OPEN_RESET: u8 = 8;
pub const OPEN_DIFF: u8 = 9;
pub const OPEN_WORKTREE: u8 = 20;
pub const OPEN_JUMP: u8 = 21;
pub const OPEN_TAG: u8 = 22;
pub const OPEN_REMOTE: u8 = 23;
pub const OPEN_CHERRY_PICK: u8 = 24;
pub const OPEN_REBASE: u8 = 26;
pub const OPEN_RUN: u8 = 27;
pub const OPEN_REVERT: u8 = 25;
pub const OPEN_SHOW_REFS: u8 = 28;
pub const OPEN_INIT: u8 = 29;
/// `I`'s confirmation, when the target is already inside a repository.
pub const CONFIRM_INIT: u8 = 30;
pub const OPEN_CLONE: u8 = 31;
pub const OPEN_CHERRY: u8 = 32;
pub const OPEN_NOTES: u8 = 33;
pub const OPEN_SUBMODULE: u8 = 34;
/// `o k`'s confirmation, when the module has uncommitted changes.
pub const CONFIRM_REMOVE_MODULE: u8 = 35;
pub const OPEN_SUBTREE: u8 = 36;
pub const OPEN_AM: u8 = 37;
pub const OPEN_PATCH: u8 = 38;
pub const SAVE_PATCH: u8 = 39;
/// `x`, `magit-reset-quickly` - a bare prompt, the same shape as `I`/`Y`.
pub const RESET_QUICKLY: u8 = 40;
/// `R`, `magit-file-rename` - a bare prompt with its wording overridden
/// (`Modal::prompt_with`), since it needs to name the file being moved.
pub const RENAME_FILE: u8 = 41;
/// `u`'s "set" half, opened from inside the branch popup's own Configure
/// column when the branch has no upstream yet - a bare prompt, the same
/// shape as `x`, reached by `App::toggle_upstream` rather than a row's own
/// `command` field (the *unset* half needs no prompt at all, so the row
/// itself is a bare `Command::Dispatch`).
pub const SET_UPSTREAM: u8 = 42;
/// Rows that run a status-buffer action rather than opening another popup.
/// The popup closes first, then the action runs against whatever the cursor
/// is on - which is still the row it was on when the popup opened.
pub const RUN_STAGE: u8 = 10;
pub const RUN_UNSTAGE: u8 = 11;
pub const RUN_DISCARD: u8 = 12;
pub const RUN_STAGE_ALL: u8 = 13;
pub const RUN_UNSTAGE_ALL: u8 = 14;
pub const RUN_REFRESH: u8 = 15;
pub const RUN_APPLY: u8 = 16;
pub const RUN_REVERSE: u8 = 17;
/// `magit-mode-bury-buffer`. Unlike its neighbours this one can end the
/// session - `App::bury` answers `Flow::Quit` in the status buffer - which
/// the modal key path had no way to express, hence `App::pending_quit`.
pub const RUN_BURY: u8 = 18;
pub const OPEN_BISECT: u8 = 43;
pub const OPEN_DIFF_REFRESH: u8 = 44;
pub const OPEN_GITIGNORE: u8 = 45;
pub const OPEN_LOG_REFRESH: u8 = 46;
const UNIMPLEMENTED: u8 = 255;

/// Where the popup was opened from. Magit gates two of its rows on the
/// major mode (`:if-mode magit-status-mode` / `:if-not-mode`), and which
/// buffer is showing is the whole of what the dispatch popup needs to know
/// about its surroundings.
#[derive(Clone, Copy, Default)]
pub struct Ctx {
    pub status_buffer: bool,
}

fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
}
fn in_status(ctx: &Ctx) -> bool {
    ctx.status_buffer
}
fn outside_status(ctx: &Ctx) -> bool {
    !ctx.status_buffer
}

macro_rules! row {
    ($key:literal, $group:literal, $help:literal, dispatch $tag:expr) => {
        row!($key, $group, $help, dispatch $tag, if always)
    };
    ($key:literal, $group:literal, $help:literal, dispatch $tag:expr, if $available:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: $available,
            enabled: always,
            command: Command::Dispatch($tag),
        }
    };
    ($key:literal, $group:literal, $help:literal) => {
        row!($key, $group, $help, if always)
    };
    ($key:literal, $group:literal, $help:literal, if $available:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: $available,
            enabled: never,
            command: Command::Dispatch(UNIMPLEMENTED),
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    row!("A", "Transient and dwim commands", "Apply", dispatch OPEN_CHERRY_PICK),
    row!("b", "Transient and dwim commands", "Branch", dispatch OPEN_BRANCH),
    row!("B", "Transient and dwim commands", "Bisect", dispatch OPEN_BISECT),
    row!("c", "Transient and dwim commands", "Commit", dispatch OPEN_COMMIT),
    row!("C", "Transient and dwim commands", "Clone", dispatch OPEN_CLONE),
    row!("d", "Transient and dwim commands", "Diff", dispatch OPEN_DIFF),
    row!("D", "Transient and dwim commands", "Diff (change)", dispatch OPEN_DIFF_REFRESH),
    row!("e", "Transient and dwim commands", "Ediff (dwim)"),
    row!("E", "Transient and dwim commands", "Ediff"),
    row!("f", "Transient and dwim commands", "Fetch", dispatch OPEN_FETCH),
    row!("F", "Transient and dwim commands", "Pull", dispatch OPEN_PULL),
    row!("h", "Transient and dwim commands", "Help"),
    // `:if-derived magit-mode`, which every wagit buffer satisfies, so the
    // row is always listed. `magit-describe-section` itself is a debugging
    // command wagit has no equivalent of, hence dimmed.
    row!("H", "Transient and dwim commands", "Section info"),
    row!("i", "Transient and dwim commands", "Ignore", dispatch OPEN_GITIGNORE),
    row!("I", "Transient and dwim commands", "Init", dispatch OPEN_INIT),
    // Magit binds `j` twice and picks by mode: `magit-status-jump` in the
    // status buffer, `magit-status-quick` anywhere else. Two rows on one
    // key, each available in exactly one buffer, is that pair - not a
    // choice wagit is making.
    row!("j", "Transient and dwim commands", "Jump to section", dispatch OPEN_JUMP, if in_status),
    row!("j", "Transient and dwim commands", "Display status", if outside_status),
    row!("J", "Transient and dwim commands", "Display buffer"),
    row!("l", "Transient and dwim commands", "Log", dispatch OPEN_LOG_MENU),
    row!("L", "Transient and dwim commands", "Log (change)", dispatch OPEN_LOG_REFRESH),
    row!("m", "Transient and dwim commands", "Merge", dispatch OPEN_MERGE),
    row!("M", "Transient and dwim commands", "Remote", dispatch OPEN_REMOTE),
    row!("o", "Transient and dwim commands", "Submodule", dispatch OPEN_SUBMODULE),
    row!("O", "Transient and dwim commands", "Subtree", dispatch OPEN_SUBTREE),
    row!("P", "Transient and dwim commands", "Push", dispatch OPEN_PUSH),
    row!("Q", "Transient and dwim commands", "Command"),
    row!("r", "Transient and dwim commands", "Rebase", dispatch OPEN_REBASE),
    row!("t", "Transient and dwim commands", "Tag", dispatch OPEN_TAG),
    row!("T", "Transient and dwim commands", "Note", dispatch OPEN_NOTES),
    row!("V", "Transient and dwim commands", "Revert", dispatch OPEN_REVERT),
    row!("w", "Transient and dwim commands", "Apply patches", dispatch OPEN_AM),
    row!("W", "Transient and dwim commands", "Format patches", dispatch OPEN_PATCH),
    row!("X", "Transient and dwim commands", "Reset", dispatch OPEN_RESET),
    row!("y", "Transient and dwim commands", "Show Refs", dispatch OPEN_SHOW_REFS),
    row!("Y", "Transient and dwim commands", "Cherries", dispatch OPEN_CHERRY),
    row!("z", "Transient and dwim commands", "Stash", dispatch OPEN_STASH),
    row!("Z", "Transient and dwim commands", "Worktree", dispatch OPEN_WORKTREE),
    row!("!", "Transient and dwim commands", "Run", dispatch OPEN_RUN),
    // Magit's second and third sections. `<tab>`, `<return>`, `C-x m` and
    // `C-x i` from "Essential commands" are omitted: a transient key here is
    // a single `char`, so those four aren't expressible.
    row!("a", "Applying changes", "Apply", dispatch RUN_APPLY),
    row!("v", "Applying changes", "Reverse", dispatch RUN_REVERSE),
    row!("k", "Applying changes", "Discard", dispatch RUN_DISCARD),
    row!("s", "Applying changes", "Stage", dispatch RUN_STAGE),
    row!("u", "Applying changes", "Unstage", dispatch RUN_UNSTAGE),
    row!("S", "Applying changes", "Stage all", dispatch RUN_STAGE_ALL),
    row!("U", "Applying changes", "Unstage all", dispatch RUN_UNSTAGE_ALL),
    row!("g", "Essential commands", "Refresh current buffer", dispatch RUN_REFRESH),
    row!("q", "Essential commands", "Bury current buffer", dispatch RUN_BURY),
];
