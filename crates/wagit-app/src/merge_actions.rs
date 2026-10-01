//! The merge transient's tables, from `magit-merge`'s own
//! `transient--layout`.
//!
//! Magit's merge popup is two popups behind one key. Its Arguments group
//! and its seven merge rows carry `:if-not magit-merge-in-progress-p`; a
//! second Actions group, holding only "Commit merge" and "Abort merge",
//! carries `:if magit-merge-in-progress-p`. So mid-merge the popup shows
//! exactly two rows and nothing else.
//!
//! That needs no new engine primitive: `TransientAction::available` already
//! gates *visibility* (a row that answers false disappears from rendering
//! and from dispatch alike), and the popup's `Ctx` is whatever the caller
//! puts there - here, whether a merge is underway, resolved once when the
//! popup opens.

use crate::transient::{Command, Match, Options, Switch, TransientAction, ValueReader};
use wagit_domain::GitError;
use wagit_domain::merge::{
    Switches, abort, commit_merge, merge, merge_editmsg, merge_nocommit, merge_squash,
};
use wagit_domain::service::prelude::*;

/// Whether a merge is in progress - the popup's whole context.
pub type Merging = bool;

pub fn switches_from(options: &Options) -> Switches<'_> {
    Switches {
        ff_only: options.contains("-f"),
        no_ff: options.contains("-n"),
        strategy: options.value("-s"),
    }
}

/// `magit-merge:--strategy`'s `:choices`, in its own order. Magit declares
/// the argument once, here in `magit-merge.el`, and four prefixes reference
/// it - so this list lives here and `sequence_actions` borrows it rather
/// than keeping a second copy.
pub const STRATEGIES: &[&str] = &["resolve", "recursive", "octopus", "ours", "subtree"];

pub fn strategies(_service: &dyn GitService) -> Vec<String> {
    STRATEGIES.iter().map(|s| s.to_string()).collect()
}

/// The key is the argument's own `:key "-s"`; cherry-pick and revert
/// override it to `=s`, which is the only thing that differs between the
/// three popups' copies.
pub const VALUE_OPTIONS: &[&str] = &["-s"];

pub const VALUE_READERS: &[ValueReader<dyn GitService>] = &[ValueReader {
    chord: "-s",
    items: strategies,
    default: None,
    require_match: true,
    always_read: false,
}];

const IDLE_SWITCHES: &[Switch] = &[
    Switch {
        key: "-f",
        label: "Fast-forward only (--ff-only)",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-n",
        label: "No fast-forward (--no-ff)",
        enabled: true,
        group: "Arguments",
    },
    // `transient-format-value` strips a trailing `=` from an *unset*
    // option's argument, so magit's own unset form is `--strategy`, not
    // `--strategy=` - which is the form wagit's labels carry in their
    // trailing parentheses (`switch_label` replaces that group once a value
    // is set).
    Switch {
        key: "-s",
        label: "Strategy (--strategy)",
        enabled: true,
        group: "Arguments",
    },
];

/// `magit-merge`'s `:incompatible '(("--ff-only" "--no-ff"))`: demanding a
/// fast-forward and refusing one contradict each other, and magit makes
/// both-on unreachable rather than letting git complain. `wagit_domain`
/// still passes both through if handed both - that is magit's behaviour
/// too, one layer down.
pub const INCOMPATIBLE: &[&[&str]] = &[&["-f", "-n"]];

/// Magit's Arguments group carries `:if-not magit-merge-in-progress-p`, so
/// mid-merge the popup has no switches at all - there is nothing left to
/// pass them to. `Switch::enabled` is a plain flag rather than a predicate
/// over the popup's context, so the choice is made here, when the popup is
/// built, instead of asking the engine to grow one.
pub fn switches(merging: Merging) -> &'static [Switch] {
    if merging { &[] } else { IDLE_SWITCHES }
}

fn idle(merging: &Merging) -> bool {
    !*merging
}

fn merging(merging: &Merging) -> bool {
    *merging
}

/// The candidates every one of magit's merge readers offers, minus the
/// current branch. Both `magit-read-other-branch-or-commit` and its plural
/// sibling bind `EXCLUDE` to `(magit-get-current-branch)` and delete it
/// from what they read over - so the branch being merged *into* is never
/// on the list. This used to return the recency list unfiltered, which
/// offered the current branch to `m`, `n` and `s` alike.
///
/// The list itself is `list_branches_by_recency`, which is how this
/// codebase models these readers throughout; magit's own is
/// `magit-list-refnames`, a wider set including tags.
pub fn branches(service: &dyn GitService) -> Vec<String> {
    let current = service.current_branch();
    service
        .list_branches_by_recency()
        .unwrap_or_default()
        .into_iter()
        .filter(|name| Some(name.as_str()) != current.as_deref())
        .collect()
}

fn submit_merge(
    service: &dyn GitService,
    _ctx: &Merging,
    opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    merge(service, target, switches_from(opts))
}

fn submit_nocommit(
    service: &dyn GitService,
    _ctx: &Merging,
    opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    merge_nocommit(service, target, switches_from(opts))
}

/// `magit-merge-squash` is `(defun magit-merge-squash (rev) ...)` - one
/// parameter, where `magit-merge-plain` and `magit-merge-nocommit` are
/// `(rev &optional args)` and pass `(magit-merge-arguments)`. Squash never
/// sees the popup's switches, and its docstring says so outright:
/// `(git merge --squash REV)`. Passing them turned `-f` into `--ff-only`,
/// which makes git refuse a diverged branch - the one case a squash is
/// most worth doing.
/// `e`, `magit-merge-editmsg`. The one row here that opens an editor, so
/// the one wrapped in [`Command::Terminal`]: it asks what `m` asks, and
/// differs only in that the session gives up its screen for the answer.
fn submit_editmsg(
    service: &dyn GitService,
    _ctx: &Merging,
    opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    merge_editmsg(service, target, switches_from(opts))
}

fn submit_squash(
    service: &dyn GitService,
    _ctx: &Merging,
    _opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    merge_squash(service, target, Switches::default())
}

fn run_commit_merge(
    service: &dyn GitService,
    _ctx: &Merging,
    _opts: &Options,
) -> Result<(), GitError> {
    commit_merge(service)
}

fn run_abort(service: &dyn GitService, _ctx: &Merging, _opts: &Options) -> Result<(), GitError> {
    abort(service)
}

/// `a` Absorb and `d` Dissolve hand back rather than running: both may need
/// `magit--merge-absorb`'s `yes-or-no-p` first, and a row cannot open a
/// modal - collecting an answer is the session's business.
pub const ABSORB: u8 = 1;
pub const DISSOLVE: u8 = 2;

/// `magit-read-other-local-branch` - local branches with the current one
/// removed. Absorbing or dissolving into the branch you are standing on is
/// not a thing either command can mean.
pub(crate) fn other_local_branches<C>(
    service: &dyn GitService,
    _ctx: &C,
    _answers: &[String],
) -> Vec<String> {
    wagit_domain::branch::other_local_branch_candidates(service)
}

const ABSORB_STEPS: &[crate::transient::Step<dyn GitService, Merging>] =
    &[crate::transient::Step {
        require_match: Match::Exact,
        prompt: "Absorb branch (enter to confirm, esc to cancel):",
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
        items: Some(other_local_branches),
        initial: None,
    }];

/// Magit words this one with the branch being merged *away*
/// (``Merge `%s' into``). wagit's step prompts are `&'static str` - the
/// view borrows them - so the branch is named by the concept rather than
/// by name; every wagit prompt already departs from magit's wording this
/// way, carrying its own "(enter to confirm, esc to cancel)".
const DISSOLVE_STEPS: &[crate::transient::Step<dyn GitService, Merging>] =
    &[crate::transient::Step {
        require_match: Match::Exact,
        prompt: "Merge the current branch into (enter to confirm, esc to cancel):",
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
        items: Some(other_local_branches),
        initial: None,
    }];

/// `p`, `magit-merge-preview`.
pub const PREVIEW: u8 = 3;

/// `magit-read-other-branch-or-commit "Preview merge"`, whose candidates
/// are the same recency-ordered list the merge rows read.
pub const PREVIEW_STEPS: &[crate::transient::Step<dyn GitService, Merging>] =
    &[crate::transient::Step {
        // `magit-read-other-branch-or-commit`, whose REQUIRE-MATCH is `'any`:
        // a revision that names no branch is still previewable.
        require_match: Match::NonEmpty,
        prompt: "Preview merge (enter to confirm, esc to cancel):",
        items: Some(other_branch_or_commit),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    }];

/// The candidates `magit-read-other-branch-or-commit` offers: branches by
/// recency, minus the one being merged *into*.
pub(crate) fn other_branch_or_commit<C>(
    service: &dyn GitService,
    _ctx: &C,
    _answers: &[String],
) -> Vec<String> {
    branches(service)
}

/// `magit-read-other-branch-or-commit`'s prompt for squash, shared with
/// the cherry-pick popup's `m` - one command means one prompt, the same
/// way magit's two prefixes name one symbol.
pub const SQUASH_PROMPT: &str = "Squash merge from (enter to confirm, esc to cancel):";

macro_rules! picks_a_branch {
    ($key:expr, $help:expr, $prompt:expr, $submit:expr) => {
        TransientAction {
            key: $key,
            group: "Merge",
            help: $help,
            available: idle,
            enabled: |_| true,
            command: Command::NeedsSelection {
                prompt: $prompt,
                items: branches,
                require_match: Match::NonEmpty,
                on_submit: $submit,
            },
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Merging, GitError>] = &[
    picks_a_branch!(
        "m",
        "Merge",
        "Merge branch or revision (enter to confirm, esc to cancel):",
        submit_merge
    ),
    TransientAction {
        key: "e",
        group: "Merge",
        help: "Merge and edit message",
        available: idle,
        enabled: |_| true,
        command: Command::Terminal(&Command::NeedsSelection {
            prompt: "Merge branch or revision (enter to confirm, esc to cancel):",
            items: branches,
            require_match: Match::NonEmpty,
            on_submit: submit_editmsg,
        }),
    },
    picks_a_branch!(
        "n",
        "Merge but don't commit",
        "Merge without committing (enter to confirm, esc to cancel):",
        submit_nocommit
    ),
    TransientAction {
        key: "a",
        group: "Merge",
        help: "Absorb",
        available: idle,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: ABSORB,
            steps: ABSORB_STEPS,
        },
    },
    // `magit-merge-preview`, which reads a revision and opens a buffer
    // rather than running anything - so the row hands its answer back.
    TransientAction {
        key: "p",
        group: "Merge",
        help: "Preview merge",
        available: idle,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: PREVIEW,
            steps: PREVIEW_STEPS,
        },
    },
    picks_a_branch!("s", "Squash merge", SQUASH_PROMPT, submit_squash),
    TransientAction {
        key: "d",
        group: "Merge",
        help: "Dissolve",
        available: idle,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: DISSOLVE,
            steps: DISSOLVE_STEPS,
        },
    },
    // The other popup: while a merge is underway these two are all Magit
    // shows, and everything above disappears.
    TransientAction {
        key: "m",
        group: "Actions",
        help: "Commit merge",
        available: merging,
        enabled: |_| true,
        command: Command::Immediate(run_commit_merge),
    },
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Abort merge",
        available: merging,
        enabled: |_| true,
        command: Command::Immediate(run_abort),
    },
];
