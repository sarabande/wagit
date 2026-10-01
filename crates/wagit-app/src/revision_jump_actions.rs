//! `magit-revision-jump` (magit-diff.el:2224), the menu `j` opens in a
//! revision buffer for anything but a plain file row - `App::open_jump`
//! degrades straight to `magit-jump-to-diffstat-or-diff` (#162) for that
//! one case instead, matching the command's own `interactive` spec:
//! `(list (or (not (magit-section-match 'file)) current-prefix-arg))`.
//!
//! Layout dumped from a real Doom Magit at `transient-default-level 4`:
//!
//! ```text
//! [Jump to]
//!   h   Headings                    magit-jump-to-revision-headers
//!   m   Message                     magit-jump-to-revision-message
//!   n   Notes                       magit-jump-to-revision-notes
//!   s   Diffstat                    magit-jump-to-revision-diffstat
//!   d   Diff                        magit-jump-to-revision-diff
//! [Jump using]
//!   j   Imenu                       imenu
//! ```
//!
//! Every row is a plain suffix with no switches of its own, so `SWITCHES`
//! is empty - the same shape the status buffer's `magit-status-jump` table
//! already has.

use crate::transient::{Command, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

pub const SWITCHES: &[Switch] = &[];

/// What the popup needs to know about the buffer it will jump around in -
/// resolved once when it opens, as Magit resolves every `:inapt-if-not`
/// while laying the transient out, since nothing can change the buffer
/// underneath while the popup is up.
#[derive(Clone, Default)]
pub struct Ctx {
    /// `(headers)`'s identity lines. `revision_heading` always emits the
    /// first of them (even folded, even for a root commit), so this is
    /// read from the buffer rather than hardcoded `true` only to keep one
    /// source of truth with the other three.
    pub headers: bool,
    /// The commit-message section. Magit's own inserter always creates
    /// one, falling back to a literal "(no message)" line when the commit
    /// has none (`magit-insert-revision-message`'s `cond-let*` else
    /// clause) - wagit does not draw that fallback, so a message-less
    /// commit leaves nothing to jump to and this row dims rather than
    /// landing nowhere.
    pub message: bool,
    /// Whether `--stat` drew a diffstat at all.
    pub diffstat: bool,
    /// Whether the commit has a diff to show - false for a merge, whose
    /// revision buffer draws `Node::Empty` instead of any `Node::File`.
    pub diff: bool,
}

pub const JUMP_HEADERS: u8 = 0;
pub const JUMP_MESSAGE: u8 = 1;
pub const JUMP_DIFFSTAT: u8 = 2;
pub const JUMP_DIFF: u8 = 3;
/// Notes and Imenu both land here - neither has a wagit equivalent (no
/// notes read into the revision buffer at all; no code-navigation index),
/// so the tag only has to be distinct from the four rows above it. Both
/// rows are `enabled: never`, so this is never actually reached except by
/// a bug bypassing that gate - which is what makes it safe to share.
const UNIMPLEMENTED: u8 = 255;

fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
}

macro_rules! jump {
    ($key:literal, $group:literal, $help:literal, $tag:expr, $enabled:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: $enabled,
            command: Command::Dispatch($tag),
        }
    };
    // A row wagit has no equivalent for at all.
    ($key:literal, $group:literal, $help:literal) => {
        jump!($key, $group, $help, UNIMPLEMENTED, never)
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    jump!("h", "Jump to", "Headings", JUMP_HEADERS, |c| c.headers),
    jump!("m", "Jump to", "Message", JUMP_MESSAGE, |c| c.message),
    // magit's own inserter reads git notes for the commit and draws them
    // as a section; wagit reads no notes into the revision buffer at all,
    // so there is nothing here to jump to whatever the commit carries.
    jump!("n", "Jump to", "Notes"),
    jump!("s", "Jump to", "Diffstat", JUMP_DIFFSTAT, |c| c.diffstat),
    jump!("d", "Jump to", "Diff", JUMP_DIFF, |c| c.diff),
    // Emacs' own buffer index - nothing to port, the same reasoning as
    // `H` "Section info" and the status popup's own `j` Imenu row.
    jump!("j", "Jump using", "Imenu"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(ctx: &Ctx) -> Vec<(&'static str, bool)> {
        ACTIONS.iter().map(|a| (a.key, (a.enabled)(ctx))).collect()
    }

    #[test]
    fn every_row_gates_on_its_own_section_alone() {
        let none = Ctx::default();
        assert_eq!(
            rows(&none),
            vec![
                ("h", false),
                ("m", false),
                ("n", false),
                ("s", false),
                ("d", false),
                ("j", false),
            ]
        );
        let all = Ctx {
            headers: true,
            message: true,
            diffstat: true,
            diff: true,
        };
        assert_eq!(
            rows(&all),
            vec![
                ("h", true),
                ("m", true),
                ("n", false),
                ("s", true),
                ("d", true),
                ("j", false),
            ]
        );
    }

    /// Each row's `enabled` reads its *own* field - the all-false and
    /// all-true cases above can't tell two fields' readers apart if they
    /// were swapped, since both extremes treat every field alike. One
    /// field on at a time is what actually pins the wiring.
    #[test]
    fn each_field_gates_only_its_own_row() {
        let headers_only = Ctx {
            headers: true,
            ..Ctx::default()
        };
        assert_eq!(
            rows(&headers_only)
                .into_iter()
                .filter(|(_, on)| *on)
                .collect::<Vec<_>>(),
            vec![("h", true)]
        );
        let message_only = Ctx {
            message: true,
            ..Ctx::default()
        };
        assert_eq!(
            rows(&message_only)
                .into_iter()
                .filter(|(_, on)| *on)
                .collect::<Vec<_>>(),
            vec![("m", true)]
        );
        let diffstat_only = Ctx {
            diffstat: true,
            ..Ctx::default()
        };
        assert_eq!(
            rows(&diffstat_only)
                .into_iter()
                .filter(|(_, on)| *on)
                .collect::<Vec<_>>(),
            vec![("s", true)]
        );
        let diff_only = Ctx {
            diff: true,
            ..Ctx::default()
        };
        assert_eq!(
            rows(&diff_only)
                .into_iter()
                .filter(|(_, on)| *on)
                .collect::<Vec<_>>(),
            vec![("d", true)]
        );
    }

    /// Notes and Imenu are inapt no matter what the buffer holds - a
    /// capability gap, not a section that merely isn't on screen this
    /// time.
    #[test]
    fn notes_and_imenu_are_listed_but_never_apt() {
        let all = Ctx {
            headers: true,
            message: true,
            diffstat: true,
            diff: true,
        };
        for key in ["n", "j"] {
            let row = ACTIONS
                .iter()
                .find(|a| a.key == key)
                .unwrap_or_else(|| panic!("{key} is listed"));
            assert!((row.available)(&all), "{key} is visible");
            assert!(!(row.enabled)(&all), "{key} is inapt");
        }
    }
}
