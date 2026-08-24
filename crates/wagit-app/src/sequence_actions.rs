//! `magit-cherry-pick` (`A`) and `magit-revert` (`V`) - two popups over one
//! `.git/sequencer`, which is why they share a module.
//!
//! Dumped at `transient-default-level 4`:
//!
//! ```text
//! magit-cherry-pick                       magit-revert
//! [Arguments]   :if-not in-progress       [Arguments]   :if-not in-progress
//!   -m Replay merge relative to parent      -m Replay merge relative to parent
//!   =s Strategy                             -e Edit commit message
//!   -F Attempt fast-forward                 -E Don't edit commit message
//!   -x Reference cherry in commit message   =s Strategy
//!   -e Edit commit messages
//! [Apply here]  [Apply elsewhere]         [Actions]     :if-not in-progress
//!   A Pick        d Donate                  V Revert commit(s)
//!   a Apply       n Spinout                 v Revert changes
//!   h Harvest     s Spinoff
//!   m Squash
//! [Actions]     :if in-progress           [Actions]     :if in-progress
//!   A Continue  s Skip  a Abort             V Continue  s Skip  a Abort
//! ```
//!
//! **While a sequence is in progress both popups are three rows and no
//! switches at all** - every other group is `:if-not
//! magit-sequencer-in-progress-p`. That is the same shape as the merge
//! popup, and resolved the same way: once, when the popup opens.
//!
//! `magit:--signoff` and `magit:--gpg-sign` are **absent, not dimmed**.
//! They are levels 6 and 5 against Doom's default 4, so magit hides them -
//! and the level lives on the command object rather than in the layout,
//! which is why a layout dump reported them as visible until the dump
//! script learned to look there.
//!
//! **`--edit` is where the two popups part company with magit.** Both run
//! through `magit-run-git-sequencer`, which hands the message to Emacs;
//! `magit-revert` even defaults to `--edit`. wagit owns the terminal and
//! cannot give it away, so `-e` is dimmed in both, and revert's `-E`
//! (`--no-edit`) starts *on* instead - not to be different, but because it
//! is the only thing wagit can honestly do, and a dim switch showing "on"
//! would claim otherwise. Cherry-pick has no such problem: without
//! `--edit`, git reuses the original message and opens nothing.

use crate::transient::{Command, Options, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

/// What both popups need to lay themselves out: whether a sequence is
/// half-finished, and the commit at point for the rows that need a target.
///
/// Both are resolved when the popup opens, as magit resolves `:if` and
/// reads `magit-region-values`/point at the same moment.
#[derive(Clone, Default)]
pub struct Sequencing {
    pub in_progress: bool,
    pub target: Option<String>,
}

fn idle(ctx: &Sequencing) -> bool {
    !ctx.in_progress
}
fn running(ctx: &Sequencing) -> bool {
    ctx.in_progress
}
fn never(_ctx: &Sequencing) -> bool {
    false
}
/// A row that applies a commit needs one to apply.
fn has_target(ctx: &Sequencing) -> bool {
    !ctx.in_progress && ctx.target.is_some()
}

const CHERRY_PICK_SWITCHES: &[Switch] = &[
    Switch {
        key: "-m",
        label: "Replay merge relative to parent",
        enabled: false,
        group: "Arguments",
    },
    Switch {
        key: "=s",
        label: "Strategy",
        enabled: false,
        group: "Arguments",
    },
    Switch {
        key: "-F",
        label: "Attempt fast-forward",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-x",
        label: "Reference cherry in commit message",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-e",
        label: "Edit commit messages",
        enabled: false,
        group: "Arguments",
    },
];

const REVERT_SWITCHES: &[Switch] = &[
    Switch {
        key: "-m",
        label: "Replay merge relative to parent",
        enabled: false,
        group: "Arguments",
    },
    Switch {
        key: "-e",
        label: "Edit commit message",
        enabled: false,
        group: "Arguments",
    },
    Switch {
        key: "-E",
        label: "Don't edit commit message",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "=s",
        label: "Strategy",
        enabled: false,
        group: "Arguments",
    },
];

/// Magit's prefix `:value`. Cherry-pick's is magit's own `'("--ff")`;
/// revert's is `-E` where magit has `-e`, for the reason in the module
/// comment.
pub const CHERRY_PICK_DEFAULTS: &[&str] = &["-F"];
pub const REVERT_DEFAULTS: &[&str] = &["-E"];

/// `magit-cherry-pick`'s `:incompatible '(("--ff" "-x"))`: referencing the
/// cherry rewrites the message, and a fast-forward rewrites nothing.
pub const CHERRY_PICK_INCOMPATIBLE: &[&[&str]] = &[&["-F", "-x"]];

/// Switches vanish entirely while a sequence is in progress - magit's
/// `:if-not` on the whole Arguments group, not a dimming.
pub fn cherry_pick_switches(in_progress: bool) -> &'static [Switch] {
    if in_progress {
        &[]
    } else {
        CHERRY_PICK_SWITCHES
    }
}

pub fn revert_switches(in_progress: bool) -> &'static [Switch] {
    if in_progress { &[] } else { REVERT_SWITCHES }
}

fn pick(
    service: &dyn GitService,
    ctx: &Sequencing,
    opts: &Options,
    no_commit: bool,
) -> Result<(), GitError> {
    let Some(target) = &ctx.target else {
        return Ok(());
    };
    service.cherry_pick(target, opts.contains("-F"), opts.contains("-x"), no_commit)
}

fn run_revert(service: &dyn GitService, ctx: &Sequencing, no_commit: bool) -> Result<(), GitError> {
    let Some(target) = &ctx.target else {
        return Ok(());
    };
    service.revert(target, no_commit)
}

fn resume(service: &dyn GitService, _ctx: &Sequencing, _opts: &Options) -> Result<(), GitError> {
    service.sequencer_continue()
}
fn skip(service: &dyn GitService, _ctx: &Sequencing, _opts: &Options) -> Result<(), GitError> {
    service.sequencer_skip()
}
fn abort(service: &dyn GitService, _ctx: &Sequencing, _opts: &Options) -> Result<(), GitError> {
    service.sequencer_abort()
}

fn pick_commit(s: &dyn GitService, c: &Sequencing, o: &Options) -> Result<(), GitError> {
    pick(s, c, o, false)
}
fn pick_no_commit(s: &dyn GitService, c: &Sequencing, o: &Options) -> Result<(), GitError> {
    pick(s, c, o, true)
}
fn revert_commit(s: &dyn GitService, c: &Sequencing, _o: &Options) -> Result<(), GitError> {
    run_revert(s, c, false)
}
fn revert_no_commit(s: &dyn GitService, c: &Sequencing, _o: &Options) -> Result<(), GitError> {
    run_revert(s, c, true)
}

/// A row magit lists that wagit has no machinery for: `h`/`m`/`d`/`n`/`s`
/// all move a commit *between* branches, which is a rebase underneath.
macro_rules! unimplemented_row {
    ($key:literal, $group:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: idle,
            enabled: never,
            command: Command::Dispatch(255),
        }
    };
}

pub const CHERRY_PICK_ACTIONS: &[TransientAction<dyn GitService, Sequencing, GitError>] = &[
    TransientAction {
        key: "A",
        group: "Apply here",
        help: "Pick",
        available: idle,
        enabled: has_target,
        command: Command::Immediate(pick_commit),
    },
    // Magit's Apply is `cherry-pick --no-commit`: the change lands in the
    // index and worktree without a commit of its own.
    TransientAction {
        key: "a",
        group: "Apply here",
        help: "Apply",
        available: idle,
        enabled: has_target,
        command: Command::Immediate(pick_no_commit),
    },
    unimplemented_row!("h", "Apply here", "Harvest"),
    unimplemented_row!("m", "Apply here", "Squash"),
    unimplemented_row!("d", "Apply elsewhere", "Donate"),
    unimplemented_row!("n", "Apply elsewhere", "Spinout"),
    unimplemented_row!("s", "Apply elsewhere", "Spinoff"),
    // The three rows both popups grow while a sequence is in progress. Only
    // the Continue key differs, and it follows each popup's own dispatch
    // key - `A` for cherry-pick, `V` for revert.
    TransientAction {
        key: "A",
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
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Abort",
        available: running,
        enabled: running,
        command: Command::Immediate(abort),
    },
];

pub const REVERT_ACTIONS: &[TransientAction<dyn GitService, Sequencing, GitError>] = &[
    TransientAction {
        key: "V",
        group: "Actions",
        help: "Revert commit(s)",
        available: idle,
        enabled: has_target,
        command: Command::Immediate(revert_commit),
    },
    TransientAction {
        key: "v",
        group: "Actions",
        help: "Revert changes",
        available: idle,
        enabled: has_target,
        command: Command::Immediate(revert_no_commit),
    },
    // The three rows both popups grow while a sequence is in progress. Only
    // the Continue key differs, and it follows each popup's own dispatch
    // key - `A` for cherry-pick, `V` for revert.
    TransientAction {
        key: "V",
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
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Abort",
        available: running,
        enabled: running,
        command: Command::Immediate(abort),
    },
];
