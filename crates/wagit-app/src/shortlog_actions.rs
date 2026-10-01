//! `l s`, `magit-shortlog` - a popup opened from a popup, dumped at
//! `transient-default-level` 4:
//!
//! ```text
//! [Arguments]
//!   -n     Sort by number of commits                      --numbered
//!   -s     Show commit count summary only                 --summary
//!   -e     Show email addresses                           --email
//!   -g     Group commits by                               --group=
//! [Shortlog]
//!   s      since                                          magit-shortlog-since
//!   r      range                                          magit-shortlog-range
//! ```
//!
//! **It opens with two switches on.** The prefix carries
//! `:value '("--numbered" "--summary")` - a value on the prefix itself,
//! not a mode default the way the diff popup's `--stat` arrives, which is
//! why they are in [`DEFAULTS`] rather than resolved from anywhere.
//!
//! `-f`/`-w` are level 7 and so are not drawn under Doom's default level
//! 4, exactly as they are absent from the dump above.
//!
//! Both rows fill `*magit-shortlog*` - a read-only text buffer with no
//! sections, no washer and no keymap of magit's own, which is the one
//! shape wagit had no buffer for. See `log_buffer::ShortlogBuffer`.

use crate::transient::{Command, Match, Options, Step, Switch, TransientAction, ValueReader};
use wagit_domain::GitError;
use wagit_domain::branch::checkout_candidates;
use wagit_domain::service::prelude::*;
use wagit_domain::types::ShortlogArgs;

/// `[Shortlog] r`, `magit-shortlog-range`.
pub const RANGE: u8 = 1;
/// `[Shortlog] s`, `magit-shortlog-since`.
pub const SINCE: u8 = 2;

/// The branch or commit at point when `l` was opened, which is the
/// *first* thing `magit-read-branch-or-commit` defaults to - ahead of the
/// current tag `s` passes it. Carried from `l`'s own `Ctx`, since the
/// shortlog popup is opened from there and point has not moved.
pub type Ctx = Option<String>;

fn always(_ctx: &Ctx) -> bool {
    true
}

pub const SWITCHES: &[Switch] = &[
    Switch {
        key: "-n",
        label: "Sort by number of commits (--numbered)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-s",
        label: "Show commit count summary only (--summary)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-e",
        label: "Show email addresses (--email)",
        enabled: true,
        group: "Arguments",
    },
    // **A `transient-option` with `:choices`, not a cycling infix** - read
    // off the live layout rather than guessed from the spec:
    //
    //   (transient-option :key "-g" :description "Group commits by"
    //                     :argument "--group="
    //                     :choices ("author" "committer" "trailer:"))
    //
    // That is the same class as `=s --strategy=`, whose reader arm in
    // `transient-infix-read` is
    // `(completing-read prompt choices nil t ...)` - REQUIRE-MATCH `t`, so
    // the three names and nothing else.
    //
    // **`trailer:` is offered bare and git accepts it.** This row was
    // filed (#84) on the theory that a bare `trailer:` would be an
    // argument git rejects, since the real form is
    // `--group=trailer:<token>`. It is not: `git shortlog --group=trailer:`
    // exits 0 and prints *nothing*, having grouped by a trailer whose name
    // is empty. So there is no half-parity to avoid - magit offers the
    // bare prefix, git takes it, and the empty result is what both show.
    Switch {
        key: "-g",
        label: "Group commits by (--group)",
        enabled: true,
        group: "Arguments",
    },
];

/// `magit-shortlog`'s `-g` `:choices`, in its own order.
pub const GROUPS: &[&str] = &["author", "committer", "trailer:"];

pub fn groups(_service: &dyn GitService) -> Vec<String> {
    GROUPS.iter().map(|g| g.to_string()).collect()
}

pub const VALUE_OPTIONS: &[&str] = &["-g"];

/// REQUIRE-MATCH `t`: a `transient-option` carrying `:choices` reads with
/// `(completing-read prompt choices nil t ...)`, so typed text that is not
/// one of the three is refused. The same reader `=s --strategy=` uses, and
/// the second picker in wagit that refuses typed text.
pub const VALUE_READERS: &[ValueReader<dyn GitService>] = &[ValueReader {
    chord: "-g",
    items: groups,
    default: None,
    require_match: true,
    always_read: false,
}];

/// The prefix's own `:value`, which is why the popup opens with two
/// switches already on.
pub const DEFAULTS: &[&str] = &["-n", "-s"];

/// `magit-shortlog-range` reads with `magit-read-range-or-commit`, so a
/// bare revision is as valid an answer as a range.
const RANGE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    prompt: "Shortlog for revision or range (enter to confirm, esc to cancel):",
    items: Some(|service, _ctx, _answers| checkout_candidates(service)),
    // `magit-read-range-or-commit` is a `magit-completing-read` with
    // REQUIRE-MATCH nil: a range is typed rather than picked, so the
    // candidates are a convenience and anything non-empty is an answer.
    require_match: Match::NonEmpty,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    initial: None,
}];

/// `magit-shortlog-since` reads with
/// `(magit-read-branch-or-commit "Shortlog since" (magit-get-current-tag))`.
///
/// **The default is a chain, not the tag alone.**
/// `magit-read-branch-or-commit`'s DEF is
/// `(or branch-at-point commit-at-point secondary-default current)` - so
/// the tag it is *passed* is third in line, behind whatever is at point,
/// and the current branch catches the case where there is no tag. Reading
/// only the second half of that call would have made the tag the default
/// unconditionally, which it is not.
const SINCE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    prompt: "Shortlog since (enter to confirm, esc to cancel):",
    items: Some(|service, _ctx, _answers| checkout_candidates(service)),
    // `'any`, the fourth argument to its `magit-completing-read`.
    require_match: Match::NonEmpty,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    initial: Some(|service, at_point, _answers| {
        at_point
            .clone()
            .or_else(|| service.current_tag())
            .or_else(|| service.current_branch())
            .unwrap_or_default()
    }),
}];

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "s",
        group: "Shortlog",
        help: "since",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: SINCE,
            steps: SINCE_STEPS,
        },
    },
    TransientAction {
        key: "r",
        group: "Shortlog",
        help: "range",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: RANGE,
            steps: RANGE_STEPS,
        },
    },
];

/// The popup's switches as the arguments the command runs with.
pub fn args_from(options: &Options) -> ShortlogArgs {
    ShortlogArgs {
        numbered: options.contains("-n"),
        summary: options.contains("-s"),
        email: options.contains("-e"),
        group: options.value("-g").map(str::to_string),
    }
}
