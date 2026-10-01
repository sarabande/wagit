//! The magit-dispatch (`?`) popup's 28 rows, ported verbatim (key, label,
//! ordering) from a real Magit's own dispatch buffer - see the design doc's
//! captured dump. `Command::Dispatch` tags are read back by
//! `App::handle_modal_key`'s `Outcome::Dispatch` arm to swap in the popup
//! the row names (Commit/Push/Stash/Log); everything else is a real Magit
//! row wagit doesn't implement yet, greyed and inert.

use crate::transient::{Command, Match, Step, TransientAction};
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
/// `R`, `magit-file-rename` - a bare prompt whose step words itself from
/// [`crate::modal::PromptCtx::Rename`], since it names the file moving.
pub const RENAME_FILE: u8 = 41;
/// `u`'s "set" half, opened from inside the branch popup's own Configure
/// column when the branch has no upstream yet - a bare prompt, the same
/// shape as `x`, reached by `App::toggle_upstream` rather than a row's own
/// `command` field (the *unset* half needs no prompt at all, so the row
/// itself is a bare `Command::Dispatch`).
pub const SET_UPSTREAM: u8 = 42;
/// `D`'s `F` when the buffer has never carried a pathspec - the one
/// branch of `magit-diff-toggle-file-filter` that reads rather than
/// rotates, `(transient-infix-read 'magit:--)`.
pub const SET_FILE_FILTER: u8 = 43;
/// `magit-diff-dwim`'s fallback arm - `(call-interactively
/// #'magit-diff-range)` when nothing at point is recognisable. A
/// `Modal::Prompt` tag like `SET_FILE_FILTER` above, not a `?`-dispatch
/// one, so it is numbered with its own block.
pub const DIFF_DWIM_RANGE: u8 = 47;
/// `d w` under a prefix argument - `magit-diff-working-tree`'s own
/// `(and current-prefix-arg (magit-read-branch-or-commit ...))`, once the
/// revision it asked for is given. A `Modal::Prompt` tag like
/// `DIFF_DWIM_RANGE` above, and numbered in the same block.
pub const DIFF_WORKTREE_REV: u8 = 65;
/// `C s` under a prefix argument, once the depth is given (#155).
pub const CLONE_DEPTH: u8 = 66;
/// `o k`'s second question, asked after the module is already gone:
/// whether to delete its gitdir too (#155). The gitdir *name* travels as
/// the answer, since `submodule foreach` cannot be asked again by then.
pub const TRASH_MODULE_GITDIR: u8 = 67;
/// `! m`'s file, once chosen - the read both the plain row and the
/// settings group's own `m` reach (#155). `--tool=` travels with it.
pub const MERGETOOL_FILE: u8 = 68;
/// `b l`'s second read - the starting point for a branch name that turned
/// out to be new. The name rides on the modal as
/// [`crate::modal::PromptCtx::NewBranch`].
pub const CHECKOUT_START_POINT: u8 = 48;
/// `t p`'s two questions, each of which offers `n` as an answer rather
/// than as a cancel: `magit-tag-prune` passes `'noabort`, so declining the
/// local deletion still asks about the remote one. Esc still abandons the
/// command outright, as `C-g` does there.
pub const PRUNE_TAGS_LOCAL_YES: u8 = 50;
pub const PRUNE_TAGS_LOCAL_NO: u8 = 51;
pub const PRUNE_TAGS_REMOTE_YES: u8 = 52;
pub const PRUNE_TAGS_REMOTE_NO: u8 = 53;
/// `M P`'s answers. The first three are its all-stale prompt, whose keys
/// are magit's `?s`/`?r`/`?a` - note the first *reads* `[d]efault`, a
/// mismatch reproduced from magit rather than repaired.
pub const PRUNE_REFSPECS_DEFAULT: u8 = 54;
pub const PRUNE_REFSPECS_REMOVE: u8 = 55;
pub const PRUNE_REFSPECS_ABORT: u8 = 56;
/// And the ordinary case's single confirmation.
pub const PRUNE_REFSPECS_CONFIRMED: u8 = 57;
/// `A h`'s second read - which branch to take the cherry *off*, asked only
/// when more than one contains it. The commit already chosen, and the
/// popup's arguments, travel in [`crate::modal::PromptCtx::Cherry`].
pub const HARVEST_BRANCH: u8 = 58;
/// `magit-rebase-interactive-assert`'s three answers, which the rebase
/// popup's four rewriting rows reach through `Modal::Confirm` once the
/// commit is known. The commit itself, the action and the popup's
/// arguments travel in `App::pending_rebase`, a `Modal::Confirm` carrying
/// no `Ctx` of its own - and this ladder spanning several modals rather
/// than riding on one, which is why it is not a `PromptCtx`.
///
/// The published-commits question is a plain `y`, so it needs no tag of
/// its own beyond "go on"; the merge question is magit's
/// `magit-read-char-case` with three, of which only two are tags -
/// `[a]bort` closes the modal, which is what magit's `user-error "Quit"`
/// amounts to here.
pub const REBASE_ASSERTED: u8 = 59;
/// `[s]elect other` - back to `magit-log-select`'s buffer, the same one
/// the row itself opens (#122).
pub const REBASE_SELECT_OTHER: u8 = 60;
/// `[a]bort`. An *offered* answer rather than the modal's own cancel
/// keys: magit lists it, and a key the modal does not know is ignored
/// rather than treated as no - so without a tag, `a` would sit there
/// doing nothing.
pub const REBASE_QUIT: u8 = 62;
/// `r r`'s own assert - `magit-commit-amend-assert`, reached from
/// `magit-rebase-continue` rather than from the four rewriting rows. A
/// separate tag from [`REBASE_ASSERTED`] because there is nothing left to
/// ask afterwards: the answer runs `--continue` outright, where that one
/// re-enters the two-question ladder.
pub const REBASE_CONTINUE_ASSERTED: u8 = 63;
/// `b k`'s set question, `magit-confirm t nil "Delete %d branches"` - a
/// tag rather than a `PendingAction`, because answering it opens the
/// *second* question (whether to force past unmerged work) rather than
/// running anything (#131).
pub const DELETE_BRANCHES: u8 = 64;
/// `t r`'s prompt, in the two of `magit-tag-release`'s three cases that
/// ask. Its wording can name the previous tag, so both it and the popup's
/// `-f` travel in [`crate::modal::PromptCtx::TagRelease`] and the step
/// words itself from them.
pub const CREATE_RELEASE_TAG: u8 = 49;
/// `magit-update-default-branch`, when the remote's default branch has
/// *not* changed: magit asks which upstream name to replace instead.
pub const REPLACE_DEFAULT_UPSTREAM: u8 = 44;
/// The same command when there is no local record of the old default at
/// all - `magit-read-other-local-branch`, defaulted to `master`.
pub const NAME_OLD_DEFAULT: u8 = 45;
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
/// `J`, `magit-display-repository-buffer`: read a buffer name, display it.
pub const DISPLAY_BUFFER: u8 = 100;
/// `j` outside the status buffer, `magit-status-quick`.
pub const DISPLAY_STATUS: u8 = 101;
/// `j` in the log family, `magit-log-move-to-revision`'s answer (#161).
pub const JUMP_TO_REVISION: u8 = 102;

/// Where the popup was opened from. Magit gates two of its rows on the
/// major mode (`:if-mode magit-status-mode` / `:if-not-mode`), and which
/// buffer is showing is the whole of what the dispatch popup needs to know
/// about its surroundings - plus, for `J`, which buffers currently exist to
/// switch to (`magit-get-mode-buffer`'s own candidate list, computed once
/// when the popup opens - the same "live at open time" rule every other
/// picker here follows).
#[derive(Clone, Default)]
pub struct Ctx {
    pub status_buffer: bool,
    pub open_buffers: Vec<&'static str>,
}

fn open_buffer_candidates(_env: &dyn GitService, ctx: &Ctx, _answers: &[String]) -> Vec<String> {
    ctx.open_buffers.iter().map(|s| s.to_string()).collect()
}

/// `magit--read-repository-buffer`'s own DEFAULT is `(magit-get-mode-buffer
/// 'magit-status-mode)`, and it needed no new engine mechanism to port -
/// `Step::initial` was the wrong tool (tried and reverted: it *prefills the
/// editor*, so setting it to `"Status"` pre-filtered the picker down to
/// that one candidate before a key was pressed, hiding every other open
/// buffer). What actually reproduces the DEFAULT is `PickerState`'s own
/// existing behaviour: `matches("")` returns every candidate in `items`'
/// order and `selected` starts at `0`, so RET with nothing typed already
/// takes the *first* candidate - which is `"Status"` because
/// `open_buffer_names` always puts it there. No `initial`, no new field;
/// the ordering already invoked here is the whole port.
const DISPLAY_BUFFER_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    prompt: "Display magit buffer: ",
    require_match: Match::Exact,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: Some(open_buffer_candidates),
    initial: None,
}];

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
    // `magit-info`, which opens the Magit **Info manual** in an Emacs
    // Info buffer. Permanently dim for the same reason `e`/`E` are: the
    // command is an Emacs facility, not a git one, and there is no
    // manual shipped with wagit to open.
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
    // `magit-status-quick`'s own behaviour splits on whether the status
    // buffer is already showing (refresh it) or not (display it without
    // refreshing) - and this row is only ever offered in the second case
    // (`outside_status`), so the first half is unreachable through it by
    // construction, the same partial-reachability shape several other rows
    // in this file already have - so switching to `Buffer::Status` is the
    // whole of the row. The prefix argument is not what decides that and
    // this comment used to imply it did: `outside_status` is, and #123
    // gave wagit a prefix argument without changing anything here.
    TransientAction {
        key: "j",
        group: "Transient and dwim commands",
        help: "Display status",
        available: outside_status,
        enabled: always,
        command: Command::Dispatch(DISPLAY_STATUS),
    },
    // `magit-display-repository-buffer`: read one of this repository's
    // currently-open buffers, display it - no re-read, the same read-free
    // path `bury` already gives every buffer it parks rather than drops.
    TransientAction {
        key: "J",
        group: "Transient and dwim commands",
        help: "Display buffer",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: DISPLAY_BUFFER,
            steps: DISPLAY_BUFFER_STEPS,
        },
    },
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
