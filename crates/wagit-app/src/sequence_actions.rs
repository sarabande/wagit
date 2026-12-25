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
//! **Two of `[Apply here]`'s rows are not cherry-pick commands.** `m`
//! Squash is `magit-merge-squash`, the merge popup's `s` listed again; and
//! `h`/`d`/`n`/`s` are four argument sets over `magit--cherry-move`, whose
//! sequence lives in `wagit_domain::cherry` and whose readers live in
//! `app::dispatch::sequence`. Only `A` and `a` are `magit--cherry-pick`.
//!
//! **`--edit` is where the two popups part company with magit.** Both run
//! through `magit-run-git-sequencer`, which hands the message to Emacs;
//! `magit-revert` even defaults to `--edit`. wagit owns the terminal and
//! cannot give it away, so `-e` is dimmed in both, and revert's `-E`
//! (`--no-edit`) starts *on* instead - not to be different, but because it
//! is the only thing wagit can honestly do, and a dim switch showing "on"
//! would claim otherwise. Cherry-pick has no such problem: without
//! `--edit`, git reuses the original message and opens nothing.

use crate::transient::{
    Command, ItemsFn, Match, Options, Step, Switch, TransientAction, ValueReader,
};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::service::{CherryPickOptions, RevertOptions};

/// Both popups' value options. `-m --mainline=` reads a number
/// (`transient-read-number-N+`) and `=s --strategy=` completes over a
/// fixed list; magit declares the second once
/// (`magit-merge:--strategy`) and both popups reference it, which is why
/// one table serves both here too.
pub const VALUE_OPTIONS: &[&str] = &["-m", "=s"];

pub const VALUE_READERS: &[ValueReader<dyn GitService>] = &[ValueReader {
    chord: "=s",
    items: crate::merge_actions::strategies,
    default: None,
    // A `transient-option` with `:choices` reads through
    // `(completing-read prompt choices nil t ...)` - REQUIRE-MATCH `t`,
    // so git's five names are the only answers. `-m` needs no entry: its
    // reader is a number prompt with no candidates at all.
    require_match: true,
    always_read: false,
}];

/// What both popups need: whether a sequence is half-finished, and what
/// point was on when the popup opened.
///
/// `target` is a **default, not an argument**. All four reading rows call
/// their reader unconditionally and hand it this as DEF, so a `None` here
/// costs a prefill and never a row - which is what it used to do, when the
/// rows took it directly and dimmed without it.
///
/// Both are resolved when the popup opens, as magit resolves `:if` and
/// reads point at the same moment.
#[derive(Clone, Default)]
pub struct Sequencing {
    pub in_progress: bool,
    pub target: Option<String>,
    /// The commits a region covers, in **row order** (#129).
    ///
    /// magit's `(or (magit-region-values 'commit) (magit-read-... prompt))`
    /// - the region replaces the read entirely, so a row with one reaches
    ///   git without asking anything. Empty when there is no region, which
    ///   is the `or`'s second arm.
    ///
    /// Resolved when the popup opens rather than per keypress, as `target`
    /// beside it is and for the same reason: magit resolves a transient's
    /// scope at setup. Nothing can change the region while the popup is up,
    /// since it consumes every key.
    ///
    /// **Row order, not application order.** Cherry-pick reverses this and
    /// revert does not - see [`region_picks`].
    pub region: Vec<String>,
}

/// The region's commits as **cherry-pick** wants them: reversed.
///
/// `magit-cherry-pick-read-args` is `(nreverse (magit-region-values
/// 'commit))` (magit-sequence.el:176) - a log lists newest first and a
/// sequencer must apply oldest first.
///
/// **`magit-revert-read-args` has no `nreverse`** (magit-sequence.el:394),
/// which is why revert reads `ctx.region` directly. That asymmetry is the
/// behaviour rather than an oversight in either direction: applying a range
/// goes oldest-first, undoing one goes newest-first. #129 was filed quoting
/// only the two cherry-pick sites and calling the reversal "the
/// behaviour", which it is - for one of the two commands.
fn region_picks(ctx: &Sequencing) -> Vec<String> {
    let mut commits = ctx.region.clone();
    commits.reverse();
    commits
}

/// Whether the region has already answered the commit read - magit's `or`,
/// as a [`Step`] predicate.
fn region_answers(ctx: &Sequencing) -> bool {
    !ctx.region.is_empty()
}

fn idle(ctx: &Sequencing) -> bool {
    !ctx.in_progress
}
fn running(ctx: &Sequencing) -> bool {
    ctx.in_progress
}
const CHERRY_PICK_SWITCHES: &[Switch] = &[
    Switch {
        key: "-m",
        label: "Replay merge relative to parent",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "=s",
        label: "Strategy (--strategy)",
        enabled: true,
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
        enabled: true,
        group: "Arguments",
    },
];

const REVERT_SWITCHES: &[Switch] = &[
    Switch {
        key: "-m",
        label: "Replay merge relative to parent",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-e",
        label: "Edit commit message",
        enabled: true,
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
        label: "Strategy (--strategy)",
        enabled: true,
        group: "Arguments",
    },
];

/// Magit's prefix `:value`. Cherry-pick's is magit's own `'("--ff")`;
/// revert's is `-E` where magit has `-e`, for the reason in the module
/// comment.
pub const CHERRY_PICK_DEFAULTS: &[&str] = &["-F"];
pub const REVERT_DEFAULTS: &[&str] = &["-e"];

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

/// `magit--cherry-pick`, as the two `[Apply here]` rows reach it.
///
/// **Apply removes `--ff`, and the removal is load-bearing.**
/// `magit-cherry-apply` is `(magit--cherry-pick commits (cons "--no-commit"
/// (remove "--ff" args)))`, where `magit-cherry-copy` passes `args`
/// untouched. `git cherry-pick --no-commit --ff` is not a quirk to
/// tolerate but a fatal error, and `--ff` is this prefix's own `:value` -
/// so passing the switch through made `A a` fail every time it was pressed
/// without someone first turning `-F` off.
fn pick(
    service: &dyn GitService,
    _ctx: &Sequencing,
    opts: &Options,
    commits: &[&str],
    no_commit: bool,
) -> Result<(), GitError> {
    service.cherry_pick(&CherryPickOptions {
        commits,
        edit: opts.contains("-e"),
        ff: opts.contains("-F") && !no_commit,
        reference: opts.contains("-x"),
        no_commit,
        mainline: opts.value("-m"),
        strategy: opts.value("=s"),
    })
}

fn run_revert(
    service: &dyn GitService,
    _ctx: &Sequencing,
    opts: &Options,
    commits: &[&str],
    no_commit: bool,
) -> Result<(), GitError> {
    service.revert(&RevertOptions {
        // Magit's prefix starts on `--edit`, so `-E` is what turns it off.
        edit: opts.contains("-e"),
        commits,
        no_commit,
        mainline: opts.value("-m"),
        strategy: opts.value("=s"),
    })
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

/// magit's `(or (nreverse (magit-region-values 'commit))
/// (magit-read-other-branch-or-commit prompt))` - the region wins, and the
/// read is what happens without one. `None` is "no region and nothing
/// typed", which runs nothing.
fn picked_revs(ctx: &Sequencing, rev: Option<&str>) -> Option<Vec<String>> {
    if region_answers(ctx) {
        return Some(region_picks(ctx));
    }
    rev.map(|rev| vec![rev.to_string()])
}

/// The same `or` for revert - **without** the reverse, which its own
/// read-args does not have. See [`region_picks`].
fn reverted_revs(ctx: &Sequencing, rev: Option<&str>) -> Option<Vec<String>> {
    if region_answers(ctx) {
        return Some(ctx.region.clone());
    }
    rev.map(|rev| vec![rev.to_string()])
}

/// Runs `f` over the resolved commits, or does nothing when there are
/// none - magit's `or` having found neither a region nor an answer.
///
/// The `Vec<&str>` has to outlive the call, so this holds it: four rows
/// would otherwise repeat the same `let Some(..) else` and the same
/// borrow.
fn with_revs(
    revs: Option<Vec<String>>,
    f: impl FnOnce(&[&str]) -> Result<(), GitError>,
) -> Result<(), GitError> {
    let Some(revs) = revs else {
        return Ok(());
    };
    let borrowed: Vec<&str> = revs.iter().map(String::as_str).collect();
    f(&borrowed)
}

fn pick_commit(
    s: &dyn GitService,
    c: &Sequencing,
    o: &Options,
    rev: Option<&str>,
) -> Result<(), GitError> {
    with_revs(picked_revs(c, rev), |revs| pick(s, c, o, revs, false))
}
fn pick_no_commit(
    s: &dyn GitService,
    c: &Sequencing,
    o: &Options,
    rev: Option<&str>,
) -> Result<(), GitError> {
    with_revs(picked_revs(c, rev), |revs| pick(s, c, o, revs, true))
}
fn revert_commit(
    s: &dyn GitService,
    c: &Sequencing,
    o: &Options,
    rev: Option<&str>,
) -> Result<(), GitError> {
    with_revs(reverted_revs(c, rev), |revs| {
        run_revert(s, c, o, revs, false)
    })
}
fn revert_no_commit(
    s: &dyn GitService,
    c: &Sequencing,
    o: &Options,
    rev: Option<&str>,
) -> Result<(), GitError> {
    with_revs(reverted_revs(c, rev), |revs| {
        run_revert(s, c, o, revs, true)
    })
}

/// `magit-read-other-branch-or-commit`'s DEF, which is **not** simply what
/// is at point:
///
/// ```elisp
/// (exclude (or exclude current))
/// (default (or (and (not (equal atpoint exclude))
///                   (not (and (not current) (magit-rev-equal atpoint "HEAD")))
///                   atpoint)
///              (and (not (equal current exclude)) current)
///              secondary-default
///              (magit-get-previous-branch)))
/// ```
///
/// EXCLUDE is the current branch, so the second arm is dead and this reads
/// "what is at point unless that is the branch we are standing on, else
/// the previously checked-out one".
///
/// **Skipping the exclusion is not cosmetic.** `Sequencing::target` names a
/// *branch* when the commit at point is its tip, so on the newest commit of
/// `main` this offered `main` - the one answer `other_rev` filters out of
/// the candidate list, and, accepted, a cherry-pick of HEAD onto itself
/// that leaves `CHERRY_PICK_HEAD` behind for the user to abort.
fn other_rev_default(service: &dyn GitService, ctx: &Sequencing, _answers: &[String]) -> String {
    let current = service.current_branch();
    if let Some(at) = ctx.target.as_deref()
        && Some(at) != current.as_deref()
        // The detached-HEAD guard: with no current branch, a revision at
        // point that *is* HEAD is no more use than HEAD itself.
        && !(current.is_none() && service.rev_parse(at).ok() == service.rev_parse("HEAD").ok())
    {
        return at.to_string();
    }
    wagit_domain::branch::previous_branch(service).unwrap_or_default()
}

/// `magit-read-other-branch`'s DEF, which donate's *destination* reads
/// with. Same shape as the two above, but `atpoint` is
/// `magit-branch-at-point` - branch sections only, where wagit's status
/// buffer has none - so the reachable arm is the last,
/// `(magit-get-previous-branch)`. The narrowing is the same one recorded
/// for `magit--default-starting-point`: the prefill is editable, so
/// nothing is unreachable, it is just not offered.
fn previous_branch_default(
    service: &dyn GitService,
    _ctx: &Sequencing,
    _answers: &[String],
) -> String {
    wagit_domain::branch::previous_branch(service).unwrap_or_default()
}

/// `magit-read-branch-or-commit`'s DEF - `(or branch-at-point
/// commit-at-point secondary-default current)`. It takes no EXCLUDE, so
/// unlike the reader above the current branch is both a candidate and the
/// fallback: reverting a commit on the branch you are on is the ordinary
/// case.
fn any_rev_default(service: &dyn GitService, ctx: &Sequencing, _answers: &[String]) -> String {
    ctx.target
        .clone()
        .or_else(|| service.current_branch())
        .unwrap_or_default()
}

/// `magit-read-other-branch-or-commit` - cherry-pick's reader, which binds
/// EXCLUDE to the current branch.
fn other_rev(service: &dyn GitService, _ctx: &Sequencing, answers: &[String]) -> Vec<String> {
    crate::merge_actions::other_branch_or_commit(service, &(), answers)
}

/// `magit-read-branch-or-commit` - revert's, which takes no EXCLUDE.
/// Reverting a commit on the branch you are standing on is the ordinary
/// case, so leaving it out would refuse the common one.
fn any_rev(service: &dyn GitService, _ctx: &Sequencing, _answers: &[String]) -> Vec<String> {
    service.list_branches_by_recency().unwrap_or_default()
}

/// One of the four rows that reads a commit before it runs. `available`
/// still gates on the sequencer being idle; nothing gates on point, which
/// is the whole difference from what these were.
macro_rules! reads_a_commit {
    ($key:literal, $group:literal, $help:literal, $prompt:literal, $items:expr, $default:expr, $submit:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: idle,
            enabled: idle,
            command: Command::TerminalIf(
                edits_the_message,
                &Command::Steps {
                    steps: &[Step {
                        // Both readers pass REQUIRE-MATCH `'any`.
                        require_match: Match::NonEmpty,
                        prompt: $prompt,
                        items: Some($items),
                        initial: Some($default),
                        prompt_for: None,
                        answered_by: None,
                        // magit's `or`: a region answers the read outright,
                        // so no question is asked (#129).
                        answered_by_ctx: Some(region_answers),
                        choices: None,
                    }],
                    on_submit: |service, ctx, opts, answers| {
                        // `None` when the region answered - the step was
                        // skipped and recorded nothing, so the commits come
                        // off the `Ctx` instead.
                        let rev = answers
                            .first()
                            .map(String::as_str)
                            .filter(|rev| !rev.is_empty());
                        $submit(service, ctx, opts, rev)
                    },
                },
            ),
        }
    };
}

/// Whether this press will open an editor - `-e` in both popups, which is
/// `--edit` in both. Off, the row belongs on a worker like any other; on,
/// it needs the screen.
fn edits_the_message(options: &Options) -> bool {
    options.contains("-e")
}

/// `m` Squash, which is `magit-merge-squash` - the *merge* popup's `s`
/// listed a second time under `[Apply here]`, not a cherry-pick command at
/// all. Magit declares it once in `magit-merge.el` and both prefixes name
/// that one symbol, so the two rows share a prompt and a reader here too
/// rather than keeping a second copy.
///
/// The defun takes `(rev)` and nothing else - no `(magit-merge-arguments)`
/// - so this popup's `=s` strategy and `-F` fast-forward do not reach it.
///   That is why `Options` goes unread.
fn squash(
    service: &dyn GitService,
    _ctx: &Sequencing,
    _opts: &Options,
    target: &str,
) -> Result<(), GitError> {
    wagit_domain::merge::merge_squash(service, target, Default::default())
}

/// The cherry-move family's four tags. Each names one argument set over
/// `magit--cherry-move`; the sequence itself is `wagit_domain::cherry`.
pub const HARVEST: u8 = 1;
pub const DONATE: u8 = 2;
pub const SPINOUT: u8 = 3;
pub const SPINOFF: u8 = 4;

/// `magit-cherry-harvest`'s second read, and the only one of the family's
/// questions that is *conditional*: it is asked only when more than one
/// branch contains the commit. Which branches those are is computed from
/// an answer already given, so the candidates come from the caller rather
/// than from a `Step` - see [`crate::transient::Prompt::open_over`].
///
/// Its tag lives in `dispatch_actions`, not here: it comes back through
/// `Modal::Prompt`, whose tags are one flat space shared by every bare
/// prompt in the app. The four tags above are only ever read while
/// `Modal::CherryPick` is the open modal, so they may start again at 1.
pub const HARVEST_BRANCH_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] = &[Step {
    // `(magit-completing-read "Remove 1 cherry from branch" branches nil t)`
    // - REQUIRE-MATCH `t`, so only one of the offered branches will do.
    require_match: Match::Exact,
    prompt: "Remove 1 cherry from branch (enter to confirm, esc to cancel):",
    items: None,
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `(magit-read-other-branch-or-commit "Harvest cherry")` - harvest is the
/// one row whose commit comes from somewhere *else*, so the branch being
/// harvested onto is not a candidate.
fn other_cherry<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> Vec<String> {
    crate::merge_actions::other_branch_or_commit(service, _ctx, answers)
}

/// `(magit-read-branch-or-commit "<Verb> cherry")` - the three "away" rows
/// move a commit that is on the current branch, so unlike harvest's reader
/// this one does not exclude it.
fn own_cherry<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    service.list_branches_by_recency().unwrap_or_default()
}

const fn cherry_step<C>(
    prompt: &'static str,
    items: ItemsFn<dyn GitService, C>,
    initial: crate::transient::InitialFn<dyn GitService, C>,
) -> Step<dyn GitService, C> {
    Step {
        // Both readers pass REQUIRE-MATCH `'any`: a raw revision that
        // names no branch is still a cherry.
        require_match: Match::NonEmpty,
        prompt,
        items: Some(items),
        initial: Some(initial),
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    }
}

const HARVEST_STEPS: &[Step<dyn GitService, Sequencing>] = &[cherry_step(
    "Harvest cherry (enter to confirm, esc to cancel):",
    other_cherry,
    other_rev_default,
)];

const DONATE_STEPS: &[Step<dyn GitService, Sequencing>] = &[
    cherry_step(
        "Donate cherry (enter to confirm, esc to cancel):",
        own_cherry,
        any_rev_default,
    ),
    Step {
        // `magit-read-other-branch`, which is REQUIRE-MATCH `t`.
        require_match: Match::Exact,
        prompt: "Move 1 cherry to branch (enter to confirm, esc to cancel):",
        items: Some(other_cherry),
        initial: Some(previous_branch_default),
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

/// `magit--cherry-spinoff-read-args`: the cherry, then
/// `magit-branch-read-args` - which is the *same* pair of questions the
/// branch popup's create rows ask, in the same order, so the steps come
/// from there rather than from a second copy here.
///
/// Magit's prompt really does read "1 cherries": `(format "Create branch
/// from %s cherries" (length commits))` has no singular arm, unlike the
/// donate and harvest prompts right above it, which do. The
/// `" starting at"` is `magit-read-starting-point`'s own suffix, appended
/// to whatever prompt it is handed - the branch popup's callers bake it
/// into their string, so this one has to as well.
///
/// **The second argument is what makes these rows differ from `b c`/`b n`.**
/// `magit--cherry-spinoff-read-args` passes `(magit-get-upstream-branch)`
/// as DEFAULT-START where those pass nil, and
/// `magit-read-starting-point` uses it *instead of*
/// `magit--default-starting-point` rather than after it. Reusing
/// `create_steps` without it defaulted the starting point to the current
/// branch - which for a spin-off is the one place the new branch should
/// not start.
const fn spin_steps(cherry_prompt: &'static str) -> [Step<dyn GitService, Sequencing>; 3] {
    let [start, name] = crate::branch_actions::create_steps(
        "Create branch from 1 cherries starting at",
        crate::branch_actions::upstream_start,
    );
    [
        cherry_step(cherry_prompt, own_cherry, any_rev_default),
        start,
        name,
    ]
}

const SPINOUT_STEPS: &[Step<dyn GitService, Sequencing>] =
    &spin_steps("Spinout cherry (enter to confirm, esc to cancel):");
const SPINOFF_STEPS: &[Step<dyn GitService, Sequencing>] =
    &spin_steps("Spinoff cherry (enter to confirm, esc to cancel):");

macro_rules! cherry_move_row {
    ($key:literal, $group:literal, $help:literal, $tag:expr, $steps:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: idle,
            // No `has_target`: every one of these reads its commit.
            enabled: |_| true,
            command: Command::DispatchSteps {
                tag: $tag,
                steps: $steps,
            },
        }
    };
}

pub const CHERRY_PICK_ACTIONS: &[TransientAction<dyn GitService, Sequencing, GitError>] = &[
    reads_a_commit!(
        "A",
        "Apply here",
        "Pick",
        "Cherry-pick (enter to confirm, esc to cancel):",
        other_rev,
        other_rev_default,
        pick_commit
    ),
    // Magit's Apply is `cherry-pick --no-commit`: the change lands in the
    // index and worktree without a commit of its own.
    reads_a_commit!(
        "a",
        "Apply here",
        "Apply",
        "Apply changes from commit (enter to confirm, esc to cancel):",
        other_rev,
        other_rev_default,
        pick_no_commit
    ),
    cherry_move_row!("h", "Apply here", "Harvest", HARVEST, HARVEST_STEPS),
    TransientAction {
        key: "m",
        group: "Apply here",
        help: "Squash",
        available: idle,
        // `magit-merge-squash` reads its revision before it does anything,
        // so unlike `A`/`a` above it carries no `has_target` - there is
        // nothing it needs at point to be worth pressing.
        enabled: |_| true,
        // `Command::Steps` rather than `NeedsSelection`, which carries no
        // prefill at all - and magit reads this one with the same
        // `magit-read-other-branch-or-commit` DEF as `A A`.
        command: Command::Steps {
            steps: &[cherry_step(
                crate::merge_actions::SQUASH_PROMPT,
                other_cherry,
                other_rev_default,
            )],
            on_submit: |service, ctx, opts, answers| {
                let Some(rev) = answers.first().filter(|rev| !rev.is_empty()) else {
                    return Ok(());
                };
                squash(service, ctx, opts, rev)
            },
        },
    },
    cherry_move_row!("d", "Apply elsewhere", "Donate", DONATE, DONATE_STEPS),
    cherry_move_row!("n", "Apply elsewhere", "Spinout", SPINOUT, SPINOUT_STEPS),
    cherry_move_row!("s", "Apply elsewhere", "Spinoff", SPINOFF, SPINOFF_STEPS),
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
    reads_a_commit!(
        "V",
        "Actions",
        "Revert commit(s)",
        "Revert commit (enter to confirm, esc to cancel):",
        any_rev,
        any_rev_default,
        revert_commit
    ),
    reads_a_commit!(
        "v",
        "Actions",
        "Revert changes",
        "Revert changes (enter to confirm, esc to cancel):",
        any_rev,
        any_rev_default,
        revert_no_commit
    ),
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
