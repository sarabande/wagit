//! `magit-status-jump`, the popup `j` opens in the status buffer: it moves
//! point to a section rather than scrolling the window to it.
//!
//! Its layout, dumped from a real Doom Magit at `transient-default-level 4`:
//!
//! ```text
//! [Jump to]
//!   z   Stashes                     t   Tracked files
//!   n   Untracked files             i   Ignored files
//!   u   Unstaged changes            s   Staged changes
//! []
//!   fu  Unpulled from @{upstream}   fp  Unpulled from <push-remote>
//!   pu  <computed>                  pp  Unpushed to <push-remote>
//!   a   Assume-unchanged files      w   Skip-worktree files
//! [Jump using]
//!   j   Imenu
//! ```
//!
//! **Four of those thirteen rows are missing below, and Magit is what drops
//! them, not wagit.** `magit-define-section-jumper` gives every row it
//! defines `:if (memq INSERTER magit-status-sections-hook)`, and
//! `magit-insert-tracked-files`, `-ignored-files`, `-assume-unchanged-files`
//! and `-skip-worktree-files` are none of them in the default hook (all
//! sixteen entries dumped, absent). A Magit user never sees `t`/`i`/`a`/`w`
//! here, so a wagit user doesn't either - the same reason the fetch popup
//! omits `--unshallow`.
//!
//! **The rest of that macro does the dimming for free.** Its other
//! predicate, `:inapt-if-not (magit-get-section ...)`, greys a row whose
//! section is not in the buffer at this moment - which is why `enabled`
//! below asks only "is that section on screen", and why no row needs a
//! separate notion of "a Magit row wagit can't run". `fu`/`fp`/`pp` were
//! inapt in every repository while wagit built none of those sections;
//! they came alive when it did, with this table unchanged apart from the
//! section each one names.
//!
//! Because `enabled` gates dispatch, the message
//! `magit-jump-to-*` prints when its section is missing is unreachable
//! here, exactly as it is unreachable from inside a real transient.

use wagit_view::node::SectionKind;

use crate::transient::{Command, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

/// Magit's jump transient has no switches.
pub const SWITCHES: &[Switch] = &[];

/// What the popup needs to know about the buffer it will jump around in:
/// which sections are actually on screen, and whether the commits section
/// is currently the *unpushed* one.
///
/// Resolved when the popup opens rather than per keypress, as Magit
/// resolves `:inapt-if-not` while laying the transient out - nothing can
/// change the status buffer while the popup is up.
#[derive(Clone, Default)]
pub struct Sections {
    pub present: Vec<SectionKind>,
    /// `magit-insert-unpushed-to-upstream-or-recent` inserts one section
    /// under two headings; this is which of them is showing.
    pub unpushed: bool,
}

impl Sections {
    fn has(&self, kind: SectionKind) -> bool {
        self.present.contains(&kind)
    }
}

pub const JUMP_STASHES: u8 = 0;
pub const JUMP_UNTRACKED: u8 = 1;
pub const JUMP_UNSTAGED: u8 = 2;
pub const JUMP_STAGED: u8 = 3;
pub const JUMP_COMMITS: u8 = 4;
pub const JUMP_UNPULLED_UPSTREAM: u8 = 5;
pub const JUMP_UNPULLED_PUSH_REMOTE: u8 = 6;
pub const JUMP_UNPUSHED_PUSH_REMOTE: u8 = 7;
/// A row Magit lists that wagit has no section for. It never dispatches -
/// every one of them is permanently inapt - so the tag only has to be
/// distinct.
const UNIMPLEMENTED: u8 = 255;

/// Which section a dispatched tag names. `None` for a row that can't
/// dispatch in the first place.
pub fn section_for(tag: u8) -> Option<SectionKind> {
    match tag {
        JUMP_STASHES => Some(SectionKind::Stashes),
        JUMP_UNTRACKED => Some(SectionKind::Untracked),
        JUMP_UNSTAGED => Some(SectionKind::Unstaged),
        JUMP_STAGED => Some(SectionKind::Staged),
        JUMP_COMMITS => Some(SectionKind::RecentCommits),
        JUMP_UNPULLED_UPSTREAM => Some(SectionKind::UnpulledFromUpstream),
        JUMP_UNPULLED_PUSH_REMOTE => Some(SectionKind::UnpulledFromPushRemote),
        JUMP_UNPUSHED_PUSH_REMOTE => Some(SectionKind::UnpushedToPushRemote),
        _ => None,
    }
}

fn always(_ctx: &Sections) -> bool {
    true
}
fn never(_ctx: &Sections) -> bool {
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
    // A row wagit has no equivalent for at all - only `j` Imenu now.
    // Distinct from a row whose *section* is merely absent: that one is
    // spelled out with its section and dims itself.
    ($key:literal, $group:literal, $help:literal) => {
        jump!($key, $group, $help, UNIMPLEMENTED, never)
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Sections, GitError>] = &[
    jump!("z", "Jump to", "Stashes", JUMP_STASHES, |c| c
        .has(SectionKind::Stashes)),
    jump!("n", "Jump to", "Untracked files", JUMP_UNTRACKED, |c| c
        .has(SectionKind::Untracked)),
    jump!("u", "Jump to", "Unstaged changes", JUMP_UNSTAGED, |c| c
        .has(SectionKind::Unstaged)),
    jump!("s", "Jump to", "Staged changes", JUMP_STAGED, |c| c
        .has(SectionKind::Staged)),
    // Magit's second column carries no heading of its own.
    jump!(
        "fu",
        "",
        "Unpulled from @{upstream}",
        JUMP_UNPULLED_UPSTREAM,
        |c| c.has(SectionKind::UnpulledFromUpstream)
    ),
    jump!(
        "fp",
        "",
        "Unpulled from <push-remote>",
        JUMP_UNPULLED_PUSH_REMOTE,
        |c| c.has(SectionKind::UnpulledFromPushRemote)
    ),
    // One Magit row, written twice. Its `:description` is a *function* -
    // "Unmerged into upstream" when the branch is ahead of its upstream,
    // "Recent commits" otherwise - and the two answers are the two headings
    // wagit's own commits section already alternates between. Two rows on
    // one key, each `available` in exactly one of those states, render as
    // the single row Magit draws without teaching the engine to compute a
    // label. Keep them adjacent: they are one row.
    TransientAction {
        key: "pu",
        group: "",
        help: "Unmerged into upstream",
        available: |c| c.unpushed,
        enabled: |c| c.has(SectionKind::RecentCommits),
        command: Command::Dispatch(JUMP_COMMITS),
    },
    TransientAction {
        key: "pu",
        group: "",
        help: "Recent commits",
        available: |c| !c.unpushed,
        enabled: |c| c.has(SectionKind::RecentCommits),
        command: Command::Dispatch(JUMP_COMMITS),
    },
    jump!(
        "pp",
        "",
        "Unpushed to <push-remote>",
        JUMP_UNPUSHED_PUSH_REMOTE,
        |c| c.has(SectionKind::UnpushedToPushRemote)
    ),
    // Magit's `j` here is plain `imenu`, which wagit has no equivalent of.
    jump!("j", "Jump using", "Imenu"),
];

/// The `pu` pair are `available` in complementary states, so exactly one of
/// them is ever on screen - which is what makes them read as Magit's single
/// computed-description row.
#[cfg(test)]
mod tests {
    use super::*;

    fn rows(ctx: &Sections) -> Vec<(&'static str, &'static str)> {
        ACTIONS
            .iter()
            .filter(|a| (a.available)(ctx))
            .map(|a| (a.key, a.help))
            .collect()
    }

    #[test]
    fn the_commits_row_reads_unmerged_into_upstream_only_while_ahead() {
        let ahead = Sections {
            present: vec![SectionKind::RecentCommits],
            unpushed: true,
        };
        let level = Sections {
            present: vec![SectionKind::RecentCommits],
            unpushed: false,
        };

        assert_eq!(
            rows(&ahead)
                .iter()
                .filter(|(key, _)| *key == "pu")
                .collect::<Vec<_>>(),
            vec![&("pu", "Unmerged into upstream")]
        );
        assert_eq!(
            rows(&level)
                .iter()
                .filter(|(key, _)| *key == "pu")
                .collect::<Vec<_>>(),
            vec![&("pu", "Recent commits")]
        );
    }

    /// The sections wagit never builds are listed where Magit lists them and
    /// stay inapt whatever the buffer holds - Magit's own `:inapt-if-not`,
    /// applied to a section that is never present.
    #[test]
    fn push_remote_and_unpulled_rows_are_listed_but_never_apt() {
        let everything = Sections {
            present: vec![
                SectionKind::Untracked,
                SectionKind::Unstaged,
                SectionKind::Staged,
                SectionKind::Stashes,
                SectionKind::RecentCommits,
            ],
            unpushed: true,
        };
        for key in ["fu", "fp", "pp", "j"] {
            let row = ACTIONS
                .iter()
                .find(|a| a.key == key)
                .unwrap_or_else(|| panic!("{key} is listed"));
            assert!((row.available)(&everything), "{key} is visible");
            assert!(!(row.enabled)(&everything), "{key} is inapt");
        }
    }

    /// Magit hides these four itself: their inserters are not in the default
    /// `magit-status-sections-hook`, so no Magit user sees them either.
    #[test]
    fn rows_magit_hides_under_the_default_hook_are_absent_entirely() {
        for key in ["t", "i", "a", "w"] {
            assert!(
                !ACTIONS.iter().any(|a| a.key == key),
                "{key} is not part of the default layout"
            );
        }
    }
}
