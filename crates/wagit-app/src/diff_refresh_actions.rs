//! `D`, magit's `magit-diff-refresh`: the arguments used for the diff in
//! the buffer already on screen.
//!
//! The switches are `diff_actions::SWITCHES`, shared rather than copied -
//! magit shares one `magit-diff-infix-arguments` group between `d` and `D`,
//! exactly as it shares `magit-log-infix-arguments` between `l` and `L`.
//! (The log's group carries a `--show-p` predicate that hides it outside a
//! log buffer; this one does not, so there is no reduced variant to model.)
//!
//! Bound in the diff buffer only. Magit binds `D` in `magit-mode-map`, so
//! it also edits the *status* buffer's section diff arguments
//! (`magit-diff-section-arguments`, a set kept separate from
//! `magit-diff-arguments`); wagit does not parameterise those, so `D` there
//! does nothing rather than offering rows that cannot act - the same call
//! `L` makes.

use crate::transient::{Command, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

/// `[Toggle] t`, `magit-diff-toggle-refine-hunk`.
pub const TOGGLE_REFINE: u8 = 1;
/// `[Refresh] g`: re-run the buffer's own query with the popup's
/// arguments.
pub const REFRESH_BUFFER: u8 = 2;
/// `F`, `magit-diff-toggle-file-filter` - rotates the buffer's pathspec
/// with its suspended twin, or reads one when both are empty.
pub const TOGGLE_FILE_FILTER: u8 = 3;
/// `r`, `magit-diff-switch-range-type` - `a..b` becomes `a...b` and back.
pub const SWITCH_RANGE_TYPE: u8 = 4;
/// `f`, `magit-diff-flip-revs` - `a..b` becomes `b..a`.
pub const FLIP_REVS: u8 = 5;
/// `s`, `transient-set-and-exit` - `magit-diff--set-value` without its
/// SAVE argument: `(put 'magit-diff-mode 'magit-diff-current-arguments
/// args)`, then the buffer's own arguments, then a refresh.
pub const SET_DEFAULTS: u8 = 6;
const UNIMPLEMENTED: u8 = 255;

/// Whether the diff on screen is a *plain* diff rather than a revision or
/// a stash - magit's `magit-diff-mode`, as against `magit-revision-mode`
/// and `magit-stash-mode`.
///
/// This is the popup's whole context because exactly one group turns on it:
/// `[Do]` carries `:if-mode magit-diff-mode`, so switching a range type or
/// flipping revisions is absent - not dimmed, absent - when what is showing
/// is a commit or a stash, neither of which *has* a range to flip.
pub type Ctx = bool;

fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
}
/// `:if-mode magit-diff-mode`.
fn plain_diff_only(ctx: &Ctx) -> bool {
    *ctx
}

macro_rules! row {
    ($key:literal, $group:literal, $help:literal, dispatch $tag:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: always,
            command: Command::Dispatch($tag),
        }
    };
    ($key:literal, $group:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: never,
            command: Command::Dispatch(UNIMPLEMENTED),
        }
    };
    ($key:literal, $group:literal, $help:literal, if_plain) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: plain_diff_only,
            enabled: never,
            command: Command::Dispatch(UNIMPLEMENTED),
        }
    };
    ($key:literal, $group:literal, $help:literal, if_plain, dispatch $tag:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: plain_diff_only,
            enabled: always,
            command: Command::Dispatch($tag),
        }
    };
}

/// Dumped from `magit-diff-refresh`'s `transient--layout` at
/// `transient-default-level` 4.
///
/// **`g`, `s`, `t`, `F`, and the two `[Do]` rows run.** The live set is
/// named rather than counted, and this listing had gone stale three ways
/// at once before `s` landed: it read "`g` and `t` run" long after `F`
/// went live with `--` (#23) and `r`/`f` with the range rewrites (#21),
/// and its `F` entry still gave the blocker that had been cleared. The
/// popup has a row enumeration now
/// (`the_diff_refresh_popup_partitions_its_rows_into_a_named_live_set`),
/// which is what would have caught all three.
///
/// - `w` is `transient-save-and-exit`, which reaches
///   `transient-save-values` and writes `transient-values.el`. wagit
///   writes no configuration anywhere - the same call the remote popup's
///   Variables group makes. **`s` beside it is not a lesser grade of the
///   same thing** and was wrongly filed as one: `transient-set` is
///   session-scoped memory and touches no file (#105).
/// - `T` toggles *syntax* highlighting of hunks. wagit removed syntect on
///   purpose once the diff washes stopped competing with it, and magit has
///   no syntax highlighting in a diff either by default - so this one is
///   inert the way `-x` is, not merely unimplemented.
/// - `b` locks a buffer to its subject; wagit has one pane, not buffers.
pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    row!("g", "Refresh", "buffer", dispatch REFRESH_BUFFER),
    // `transient-set-and-exit`: session-scoped memory, not a file - see
    // `log_actions`' own `s` row, which this is the twin of.
    row!("s", "Refresh", "buffer and set defaults", dispatch SET_DEFAULTS),
    // `transient-save-and-exit`, which reaches `transient-save-values`
    // and writes `transient-values.el`. wagit writes no configuration.
    row!("w", "Refresh", "buffer and save defaults"),
    row!("t", "Toggle", "hunk refinement", dispatch TOGGLE_REFINE),
    row!("T", "Toggle", "hunk fontification"),
    row!("F", "Toggle", "file filter", dispatch TOGGLE_FILE_FILTER),
    row!("b", "Toggle", "buffer lock"),
    row!("r", "Do", "switch range type", if_plain, dispatch SWITCH_RANGE_TYPE),
    row!("f", "Do", "flip revisions", if_plain, dispatch FLIP_REVS),
];
