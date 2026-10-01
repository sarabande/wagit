//! `y`, magit's `magit-show-refs` - the popup that opens the refs buffer.
//!
//! Four actions and six switches, dumped from a real Doom Magit's
//! `transient--layout` rather than recalled.
//!
//! **Every row hands a tag back rather than running a job**, for the same
//! reason the diff popup's do: what these produce is a *buffer*, and
//! building one is the session's business, not a worker's.
//!
//! All six switches run. They are `for-each-ref` predicates, and wagit's
//! read goes through gix rather than shelling out, so each is answered by
//! reachability rather than by passing a flag along: `--contains` asks
//! whether a commit is an *ancestor* of the ref, `--merged`/`--no-merged`
//! whether the ref's tip is reachable from a rev. `--sort` is a
//! comparator over what the read collected.
//!
//! **Magit lets `-m` and `-M` both be on, and git is then fatal** -
//! `--merged` with no value swallows the next argument. wagit ANDs them
//! instead, since there is no git invocation here to fail; see
//! `wagit_domain::types::RefArgs`.
//!
//! **`r` is listed only in a refs buffer**, and that is `:if-derived
//! 'magit-refs-mode` on `magit-refs-set-show-commit-count` itself rather
//! than anything in the layout - which a dump does not show, since it
//! filters by `:level` and nothing else. The suffix also carries its own
//! `:key "v"` and `:description "Change verbosity"`; the layout entry
//! overrides both, so here it is `r` with magit's longer wording.

use crate::transient::{Command, Match, Options, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::RefArgs;

/// Tags this popup hands back to `App`. Meaningful only against
/// `Modal::ShowRefs`, like every other table's tags.
pub const REFS_HEAD: u8 = 1;
pub const REFS_CURRENT: u8 = 2;
pub const REFS_OTHER: u8 = 3;
pub const SET_COUNTS: u8 = 4;
/// The three answers `r`'s prompt offers, handed back through the
/// confirmation modal rather than through this table - they are answers to
/// a `magit-read-char-case`, not rows.
pub const COUNTS_ALL: u8 = 5;
pub const COUNTS_BRANCHES: u8 = 6;
pub const COUNTS_OFF: u8 = 7;

/// Whether the popup was opened from the refs buffer - magit's
/// `:if-derived 'magit-refs-mode`, which gates `r` alone.
pub type Ctx = bool;

/// Which verbosity a confirmation tag names, or `None` when the tag is
/// not one of `r`'s three answers - which is how `App` tells this
/// confirmation apart from every other one.
pub fn count_for(tag: u8) -> Option<wagit_domain::types::RefCounts> {
    use wagit_domain::types::RefCounts;
    match tag {
        COUNTS_ALL => Some(RefCounts::All),
        COUNTS_BRANCHES => Some(RefCounts::Branches),
        COUNTS_OFF => Some(RefCounts::Off),
        _ => None,
    }
}

fn always(_ctx: &Ctx) -> bool {
    true
}

fn in_refs_buffer(ctx: &Ctx) -> bool {
    *ctx
}

macro_rules! live {
    ($key:literal, $label:literal) => {
        Switch {
            key: $key,
            label: $label,
            enabled: true,
            group: "Arguments",
        }
    };
}

/// Magit's own keys, order and descriptions. `-c` and `-s` are written as
/// `transient-define-argument`s rather than inline, so their keys come off
/// the command object; the rest sit in the layout.
pub const SWITCHES: &[Switch] = &[
    live!("-c", "Contains (--contains=)"),
    live!("-M", "Merged (--merged=)"),
    live!("-m", "Merged to HEAD (--merged)"),
    live!("-N", "Not merged (--no-merged=)"),
    live!("-n", "Not merged to HEAD (--no-merged)"),
    live!("-s", "Sort (--sort=)"),
];

/// The three that take a revision, plus the sort key.
///
/// Magit reads the revisions with `magit-transient-read-revision` and the
/// sort key with `magit-read-ref-sort`, which completes over four values
/// without requiring a match. wagit opens its line editor for all four -
/// the same primitive, minus the completion, which is what every other
/// value option here does.
pub const VALUE_OPTIONS: &[&str] = &["-c", "-M", "-N", "-s"];

/// The popup's switches as the arguments the refs buffer reads with.
///
/// Keyed by each chord's last character, as `Options` stores them - and
/// unlike the log popup's, no two of these collide.
pub fn args_from(options: &Options) -> RefArgs {
    RefArgs {
        contains: options.value("-c").map(str::to_string),
        merged_head: options.contains("-m"),
        merged: options.value("-M").map(str::to_string),
        not_merged_head: options.contains("-n"),
        not_merged: options.value("-N").map(str::to_string),
        sort: options.value("-s").map(str::to_string),
    }
}

/// The reverse, so `y` opened *from* a refs buffer arrives holding what
/// that buffer was read with - magit's `magit-show-refs-arguments`, whose
/// second branch returns `magit-buffer-refs-args` when the major mode is
/// `magit-refs-mode`.
pub fn options_from(args: &RefArgs) -> Options {
    let mut options = Options::new();
    if args.merged_head {
        options.enable("-m");
    }
    if args.not_merged_head {
        options.enable("-n");
    }
    for (value, chord) in [
        (&args.contains, "-c"),
        (&args.merged, "-M"),
        (&args.not_merged, "-N"),
        (&args.sort, "-s"),
    ] {
        if let Some(value) = value {
            options.set(chord, value);
        }
    }
    options
}

/// `o`'s candidates: magit's `magit-read-other-branch`, which offers every
/// branch name *except the one checked out* - comparing a buffer against
/// the branch you are standing on is what `c` is for.
///
/// The current branch is not passed in as `Ctx` because the service
/// already knows it, and a popup that filtered on a stale copy would
/// disagree with the checkout that happened since it opened.
fn other_branches(service: &dyn GitService) -> Vec<String> {
    let current = service
        .status()
        .map(|(branch, ..)| branch.name)
        .unwrap_or_default();
    wagit_domain::branch::checkout_candidates(service)
        .into_iter()
        .filter(|name| *name != current)
        .collect()
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "y",
        group: "Actions",
        help: "Show refs, comparing them with HEAD",
        available: always,
        enabled: always,
        command: Command::Dispatch(REFS_HEAD),
    },
    TransientAction {
        key: "c",
        group: "Actions",
        help: "Show refs, comparing them with current branch",
        available: always,
        enabled: always,
        command: Command::Dispatch(REFS_CURRENT),
    },
    TransientAction {
        key: "o",
        group: "Actions",
        help: "Show refs, comparing them with other branch",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: REFS_OTHER,
            steps: OTHER_STEPS,
        },
    },
    TransientAction {
        key: "r",
        group: "Actions",
        help: "Show refs, changing commit count display",
        available: in_refs_buffer,
        enabled: in_refs_buffer,
        command: Command::Dispatch(SET_COUNTS),
    },
];

const OTHER_STEPS: &[crate::transient::Step<dyn GitService, Ctx>] = &[crate::transient::Step {
    require_match: Match::Exact,
    prompt: "Compare with",
    items: Some(|service, _ctx, _answers| other_branches(service)),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];
