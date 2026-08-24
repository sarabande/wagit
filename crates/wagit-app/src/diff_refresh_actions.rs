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
}

/// Dumped from `magit-diff-refresh`'s `transient--layout` at
/// `transient-default-level` 4.
///
/// `g` and `t` run.
///
/// - `s`/`w` persist transient defaults, and wagit writes no configuration
///   anywhere - the same call the remote popup's Variables group makes.
/// - `T` toggles *syntax* highlighting of hunks. wagit removed syntect on
///   purpose once the diff washes stopped competing with it, and magit has
///   no syntax highlighting in a diff either by default - so this one is
///   inert the way `-x` is, not merely unimplemented.
/// - `F` filters to files, which needs the file-limiting argument `--`
///   first.
/// - `b` locks a buffer to its subject; wagit has one pane, not buffers.
pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    row!("g", "Refresh", "buffer", dispatch REFRESH_BUFFER),
    row!("s", "Refresh", "buffer and set defaults"),
    row!("w", "Refresh", "buffer and save defaults"),
    row!("t", "Toggle", "hunk refinement", dispatch TOGGLE_REFINE),
    row!("T", "Toggle", "hunk fontification"),
    row!("F", "Toggle", "file filter"),
    row!("b", "Toggle", "buffer lock"),
    row!("r", "Do", "switch range type", if_plain),
    row!("f", "Do", "flip revisions", if_plain),
];
