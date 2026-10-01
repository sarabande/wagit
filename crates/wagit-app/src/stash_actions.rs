//! The stash transient's `SWITCHES`/`ACTIONS` table and adapters onto
//! `wagit_domain::stash`'s pure functions.
//!
//! The `Stash`/`Snapshot` columns' index-only and worktree-only variants
//! run through magit's temporary-commit dance rather than a `git stash`
//! flag - there is no flag for "stash one side", which is why they were
//! the last four dimmed rows here. See `wagit_domain::stash`'s `save` for
//! the ordering and `wagit_git::commands::stash_create` for the dance.
//!
//! `r` to wip ref runs too. Magit's wip refs are a whole parallel history
//! rather than a stash variant, and most of `magit-wip.el` is hooks a
//! file-visiting editor fires - but `magit-wip-commit` is that file's one
//! manual entry point, and it is plumbing all the way down. See
//! `wagit_domain::wip`.

use crate::transient::{Command, Options, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::stash::{
    Switches, apply, format_patch, index, pop, push, push_keeping_index, snapshot, snapshot_index,
    snapshot_worktree, worktree,
};

pub const SWITCHES: &[crate::transient::Switch] = &[
    crate::transient::Switch {
        key: "-u",
        label: "Also save untracked files (--include-untracked)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-a",
        label: "Also save untracked and ignored files (--all)",
        enabled: true,
        group: "Arguments",
    },
];

/// What the stash popup resolves when it opens: the stash under point, and
/// the stashes a region covers (#132).
///
/// Two fields rather than one, because they answer different magit
/// questions. `target` is `magit-stash-at-point`, which every `Use` row's
/// own `available` consults; `region` is `(magit-region-values 'stash)`,
/// which only `magit-stash-drop` reads - and which is empty whenever there
/// is no region, that being the `if-let`'s second arm.
#[derive(Clone, Default)]
pub struct Ctx {
    pub target: Option<u32>,
    pub region: Vec<u32>,
}

/// Dropping is irreversible, so it doesn't run from the popup - the tag is
/// handed back to `App`, which opens a confirmation carrying the stash
/// index this popup was opened on.
pub const CONFIRM_DROP: u8 = 0;
/// `v`, `magit-stash-show` - opens the stash buffer `RET` on a stash row
/// already opens, rather than running anything.
pub const SHOW_STASH: u8 = 1;
/// `l`, `magit-stash-list` - opens the stashes buffer.
pub const LIST_STASHES: u8 = 2;

pub fn switches_from(options: &Options) -> Switches {
    Switches {
        include_untracked: options.contains("-u"),
        all: options.contains("-a"),
    }
}

const MESSAGE_PROMPT: &str =
    "Stash message (enter to confirm, empty for git's default, esc to cancel):";

fn submit_push(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    push(service, switches_from(opts), text)
}

fn submit_index(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    index(service, text)
}

fn submit_worktree(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    worktree(service, switches_from(opts), text)
}

fn run_snapshot_index(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
) -> Result<(), GitError> {
    snapshot_index(service)
}

fn run_snapshot_worktree(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
) -> Result<(), GitError> {
    snapshot_worktree(service, switches_from(opts))
}

/// `magit-wip-commit`. It takes none of the popup's switches: they are
/// `--include-untracked`/`--all`, which describe what a *stash* sweeps up,
/// and a wip snapshot is a commit of the tracked files either way.
fn run_wip_commit(service: &dyn GitService, _ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    wagit_domain::wip::commit(service, wagit_domain::wip::MESSAGE)
}

fn submit_push_keeping_index(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    push_keeping_index(service, switches_from(opts), text)
}

fn submit_snapshot(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    snapshot(service, switches_from(opts), text)
}

fn run_apply(service: &dyn GitService, ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    apply(service, ctx.target.expect("available() guarantees Some"))
}

fn run_pop(service: &dyn GitService, ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    pop(service, ctx.target.expect("available() guarantees Some"))
}

/// `f`: like `a`/`p`, no re-prompt for the stash - `magit-stash-format-patch`'s
/// own `(interactive (list (magit-read-stash ...)))` default is exactly the
/// one under point anyway, the same faithful simplification `a`/`p`/`b`/`B`
/// already make.
fn run_format_patch(service: &dyn GitService, ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    format_patch(service, ctx.target.expect("available() guarantees Some"))
}

/// `b` and `B` both need a stash to transform, so like Apply/Pop/Drop they
/// are only offered with one under point.
fn submit_branch(
    service: &dyn GitService,
    ctx: &Ctx,
    _opts: &Options,
    name: &str,
) -> Result<(), GitError> {
    let Some(index) = ctx.target.as_ref() else {
        return Ok(());
    };
    wagit_domain::stash::branch(service, *index, name)
}

fn submit_branch_here(
    service: &dyn GitService,
    ctx: &Ctx,
    _opts: &Options,
    name: &str,
) -> Result<(), GitError> {
    let Some(index) = ctx.target.as_ref() else {
        return Ok(());
    };
    wagit_domain::stash::branch_here(service, *index, name)
}

fn has_target(ctx: &Ctx) -> bool {
    ctx.target.is_some()
}
fn always(_ctx: &Ctx) -> bool {
    true
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "z",
        group: "Stash",
        help: "both",
        available: always,
        enabled: always,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_push,
        },
    },
    // `magit-stash-index`: the staged half alone, reversed back out of
    // index *and* worktree afterwards. Reads a message like its
    // neighbours - `magit-stash-index`'s own `interactive` is
    // `magit-stash-read-message-function`.
    TransientAction {
        key: "i",
        group: "Stash",
        help: "index",
        available: always,
        enabled: always,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_index,
        },
    },
    // `magit-stash-worktree`: the unstaged half, with what was staged
    // left staged.
    TransientAction {
        key: "w",
        group: "Stash",
        help: "worktree",
        available: always,
        enabled: always,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_worktree,
        },
    },
    TransientAction {
        key: "x",
        group: "Stash",
        help: "keeping index",
        available: always,
        enabled: always,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_push_keeping_index,
        },
    },
    TransientAction {
        key: "Z",
        group: "Snapshot",
        help: "both",
        available: always,
        enabled: always,
        command: Command::NeedsInput {
            prompt: MESSAGE_PROMPT,
            initial: crate::transient::no_prefill,
            on_submit: submit_snapshot,
        },
    },
    // The Snapshot column reads nothing: `magit-snapshot-index` has an
    // empty `interactive` and builds `WIP on <summary>` itself.
    TransientAction {
        key: "I",
        group: "Snapshot",
        help: "index",
        available: always,
        enabled: always,
        command: Command::Immediate(run_snapshot_index),
    },
    TransientAction {
        key: "W",
        group: "Snapshot",
        help: "worktree",
        available: always,
        enabled: always,
        command: Command::Immediate(run_snapshot_worktree),
    },
    // `magit-wip-commit`. Its `interactive` spec reads a message only
    // under a prefix argument, which wagit has nowhere to type - the same
    // gap `K`, `x` and `a` record - so the fixed message is the whole row.
    TransientAction {
        key: "r",
        group: "Snapshot",
        help: "to wip ref",
        available: always,
        enabled: always,
        command: Command::Immediate(run_wip_commit),
    },
    TransientAction {
        key: "a",
        group: "Use",
        help: "Apply",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_apply),
    },
    TransientAction {
        key: "p",
        group: "Use",
        help: "Pop",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_pop),
    },
    TransientAction {
        key: "k",
        group: "Use",
        help: "Drop",
        available: has_target,
        enabled: |_| true,
        command: Command::Dispatch(CONFIRM_DROP),
    },
    // `magit-stash-list`. Hands a tag back rather than running a job, for
    // the reason `v` below gives: what a read produces is a buffer. It
    // needs no stash at point - its `interactive` spec is empty, unlike
    // every other row in this column.
    TransientAction {
        key: "l",
        group: "Inspect",
        help: "List",
        available: always,
        enabled: |_| true,
        command: Command::Dispatch(LIST_STASHES),
    },
    // `magit-stash-show`. Hands a tag back rather than running a job:
    // what a read produces is a buffer, which is the session's business -
    // the same rule every diff-popup row follows.
    //
    // `available: has_target` reproduces magit's *preferred* branch
    // exactly rather than approximating it. Its `interactive` spec is
    // `(or (and (not current-prefix-arg) (magit-stash-at-point))
    // (magit-read-stash "Show stash"))` - the stash at point wins
    // outright, and only its absence reaches the prompt. That is a
    // different shape from `a`/`p`/`k`, whose own specs are a bare
    // `magit-read-stash` with no at-point branch at all.
    TransientAction {
        key: "v",
        group: "Inspect",
        help: "Show",
        available: has_target,
        enabled: |_| true,
        command: Command::Dispatch(SHOW_STASH),
    },
    TransientAction {
        key: "b",
        group: "Transform",
        help: "Branch",
        available: has_target,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: "Branch name, starting where the stash was made (enter to confirm, esc to cancel):",
            initial: crate::transient::no_prefill,
            on_submit: submit_branch,
        },
    },
    TransientAction {
        key: "B",
        group: "Transform",
        help: "Branch here",
        available: has_target,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: "Branch name, starting here (enter to confirm, esc to cancel):",
            initial: crate::transient::no_prefill,
            on_submit: submit_branch_here,
        },
    },
    TransientAction {
        key: "f",
        group: "Transform",
        help: "Format patch",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_format_patch),
    },
];
