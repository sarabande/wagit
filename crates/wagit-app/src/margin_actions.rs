//! `magit-margin-settings` - the popup `L` opens in every buffer whose
//! own mode map overrides `magit-mode-map`'s `L` (#159).
//!
//! Dumped at `transient-default-level` 4:
//!
//! ```text
//! magit-margin-settings
//!
//! [Margin]
//!   L      Toggle visibility    magit-toggle-margin
//!   l      Cycle style          magit-cycle-margin-style
//!   d      Toggle details       magit-toggle-margin-details
//!   v      Change verbosity     magit-refs-set-show-commit-count
//! ```
//!
//! **This is not `magit-log-refresh`'s `[Margin]` group**, though three of
//! the four rows are the same suffixes. The ticket flagged that as worth
//! reading rather than assuming, and the two really do differ at both
//! ends: `magit-log-refresh` carries `x` "Toggle shortstat"
//! (`magit-toggle-log-margin-style`) which this prefix has not got, and
//! this one carries `v`, which that has not. So the tables are declared
//! separately rather than shared - what they share is
//! [`MarginState`](crate::margin::MarginState)'s three methods, which is
//! the part that is genuinely one behaviour.
//!
//! **The first three rows are `:transient t`, so the popup stays open** -
//! the same shape `L`'s own margin rows already have, and the reason a
//! test that presses a row and re-opens the popup proves less than one
//! that presses twice without closing it.
//!
//! **`v` is `:transient nil`** (magit-refs.el:419) and leaves no popup
//! behind. This said "every row" until a review caught it against the
//! `dispatch/margin.rs` comment recording the opposite, two files away in
//! the same change.

use crate::transient::{Command, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

/// Whether the buffer this popup was opened over is the refs buffer,
/// which is the whole of what `v`'s `:if-derived magit-refs-mode` needs.
pub type Ctx = bool;

pub const SWITCHES: &[Switch] = &[];

/// `L`, `magit-toggle-margin`.
pub const TOGGLE_VISIBILITY: u8 = 1;
/// `l`, `magit-cycle-margin-style`.
pub const CYCLE_STYLE: u8 = 2;
/// `d`, `magit-toggle-margin-details`.
pub const TOGGLE_DETAILS: u8 = 3;
/// `v`, `magit-refs-set-show-commit-count` - the same command the `y`
/// popup's own `r` row runs, and the same three-answer
/// `magit-read-char-case` behind it.
pub const CHANGE_VERBOSITY: u8 = 4;

fn always(_: &Ctx) -> bool {
    true
}

/// `:if-derived 'magit-refs-mode` (magit-refs.el:420), read off the
/// suffix object rather than the layout - the layout entry is a bare
/// `(magit-refs-set-show-commit-count)`, so its key `v` and description
/// "Change verbosity" come from the suffix's own slots too. That is the
/// opposite of the `y` popup, where the layout entry overrides both.
fn in_refs_buffer(refs: &Ctx) -> bool {
    *refs
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "L",
        group: "Margin",
        help: "Toggle visibility",
        available: always,
        enabled: always,
        command: Command::Dispatch(TOGGLE_VISIBILITY),
    },
    TransientAction {
        key: "l",
        group: "Margin",
        help: "Cycle style",
        available: always,
        enabled: always,
        command: Command::Dispatch(CYCLE_STYLE),
    },
    TransientAction {
        key: "d",
        group: "Margin",
        help: "Toggle details",
        available: always,
        enabled: always,
        command: Command::Dispatch(TOGGLE_DETAILS),
    },
    // Listed only in the refs buffer, as magit lists it - `available`
    // rather than `enabled`, matching how `y`'s own `r` row is absent
    // outside that buffer rather than dimmed.
    TransientAction {
        key: "v",
        group: "Margin",
        help: "Change verbosity",
        available: in_refs_buffer,
        enabled: always,
        command: Command::Dispatch(CHANGE_VERBOSITY),
    },
];
