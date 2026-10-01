//! The `b`/Branch transient's actions, ported verbatim (key, group, help,
//! ordering) from a real Magit's `magit-branch` transient - dumped against
//! a scratch repo via headless Doom Emacs, the same recipe as
//! `dispatch_actions`/`log_actions`. **Every row runs.** The last dim one
//! was `d` "description", and it went the way the rest did - by reading
//! what magit's command actually is rather than by new machinery. This
//! file said "only `b` ... and `c` ... are wired up; every other row is a
//! real Magit row wagit can't run yet" until 2026-08-23, and then "eight
//! rows run ... and six stay dimmed" until the count went to zero: prefer
//! naming the live set to writing "every", and check the claim when you
//! touch it.
//! `o`/`w`/`W`/`h`/`H` and the `-r
//! --recurse-submodules` switch are hidden at real Magit's default
//! transient verbosity too, so they're omitted entirely rather than dimmed.
//!
//! The `do_checkout`/`create_and_checkout`/`checkout_candidates` pure
//! functions this wires up now live in `wagit_domain::branch` (Task 5).

use crate::transient::{Command, Match, Options, Step, TransientAction};
use wagit_domain::GitError;
use wagit_domain::branch::{
    branch_name_suggestions, checkout_candidates, create, create_and_checkout, do_checkout,
    local_branch_candidates, rename, reset, starting_point_candidates,
};
use wagit_domain::service::GitService;

pub const SWITCHES: &[crate::transient::Switch] = &[];

fn submit_checkout(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    do_checkout(service, text)
}

fn submit_create_and_checkout(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [start_point, name] = answers else {
        unreachable!("CREATE_AND_CHECKOUT_STEPS asks for exactly two")
    };
    if start_point.is_empty() || name.is_empty() {
        return Ok(());
    }
    create_and_checkout(service, name, start_point)
}

/// What the branch popup (and the reset popup, which shares its rows)
/// resolves when it opens.
///
/// `branch` is the checked-out branch, which `m` renames and which heads
/// the Configure column. `region` is `(magit-region-values 'branch t)`,
/// which only `k` reads - **local branch rows only**, see
/// `ContextProvider::region_branches` for why. Empty when there is no
/// region, which is the `if`'s second arm.
#[derive(Clone, Default)]
pub struct Current {
    pub branch: String,
    pub region: Vec<String>,
}

impl Current {
    /// The popup opened on nothing but the checked-out branch - the reset
    /// popup and `magit-branch-configure`, neither of which has a row that
    /// reads a region.
    pub fn on(branch: &str) -> Self {
        Current {
            branch: branch.to_string(),
            region: Vec::new(),
        }
    }
}

/// Whether the region has already answered `k`'s read - magit's
/// `(length> branches 1)`, as a [`Step`] predicate. A region is never one
/// row (`Outline::region` refuses it, which is the reader's own MULTIPLE
/// argument), so "non-empty" and "more than one" are the same test here.
fn region_answers(ctx: &Current) -> bool {
    !ctx.region.is_empty()
}

/// `k`, `magit-branch-delete`.
pub const DELETE: u8 = 13;

/// `magit-read-branch-prefer-other`, whose candidate list is
/// `magit-list-branch-names` - local *and* remote-tracking, since magit's
/// own body has an arm for each. The region skips it entirely.
pub const DELETE_STEPS: &[Step<dyn GitService, Current>] = &[Step {
    require_match: Match::Exact,
    prompt: "Delete branch (enter to confirm, esc to cancel):",
    items: Some(|service, _ctx: &Current, _answers| checkout_candidates(service)),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: Some(region_answers),
    choices: None,
}];

fn always(_ctx: &Current) -> bool {
    true
}

pub const CYCLE_REBASE: u8 = 1;
pub const CYCLE_PUSH_REMOTE: u8 = 2;
pub const CYCLE_PULL_REBASE: u8 = 3;
pub const CYCLE_REMOTE_PUSH_DEFAULT: u8 = 4;
pub const CYCLE_AUTO_SETUP_MERGE: u8 = 5;
pub const CYCLE_AUTO_SETUP_REBASE: u8 = 6;
/// `C`: always re-prompts for a branch (`magit-branch-configure`'s own
/// `interactive` spec only reuses the ambient scope when
/// `transient-current-command` is *not* `magit-branch`, which it always is
/// here), then opens `CONFIGURE_ACTIONS` on whichever one was picked.
pub const OPEN_CONFIGURE: u8 = 7;
/// `u`, `magit-branch.<branch>.merge/remote` - a pure toggle, checked
/// against the source (`magit-branch.el`'s `magit--git-branch:upstream`):
/// `transient-infix-read` unsets outright when a value is already cached,
/// and only prompts (`magit-read-upstream-branch`) when there is none. Both
/// halves are handled in `App::toggle_upstream` rather than here, since the
/// decision needs a live config read this table's static rows can't make.
pub const TOGGLE_UPSTREAM: u8 = 8;
/// `B`, `magit-update-default-branch` - the same command the remote
/// popup's `d u` runs. Both dispatch to one handler.
pub const UPDATE_DEFAULT_BRANCH: u8 = 9;
/// `s` new spin-off and `S` new spin-out - one command
/// (`magit--branch-spinoff`) with `checkout` set or not. They hand back
/// rather than running because the dirty-worktree case has a message to
/// show: spin-out silently becomes spin-off, and nothing else would say
/// so.
pub const SPINOFF: u8 = 11;
pub const SPINOUT: u8 = 12;
/// `l`, `magit-branch-checkout` - a dwim over one answer, so the row hands
/// that answer back rather than running: which of the three things it
/// meant is `CheckoutLists::classify`'s call, and one of the three needs a
/// second question this table cannot declare. The name rides on the modal
/// as [`crate::modal::PromptCtx::NewBranch`].
pub const CHECKOUT_LOCAL: u8 = 10;
// Note the numbering: this table's tags are one flat space shared with
// `BranchConfigure`, and a repeat is not a compile error - it is a row
// that silently runs another row's handler. `b l` did exactly that for
// one build when the spin rows were first numbered 10 and 11.

/// A cycling row's variable template - `{}` for the branch on the four
/// that are branch-scoped, no `{}` at all on the two repository-wide ones
/// (`variable_name`'s replace is then a no-op) - and where its choices
/// come from. Two of the six need a fresh remotes list rather than a fixed
/// one, unlike every cycling row `remote_actions` has.
pub enum Choices {
    Fixed(&'static [&'static str]),
    Remotes,
}

impl Choices {
    pub fn resolve(&self, service: &dyn GitService) -> Vec<String> {
        match self {
            Choices::Fixed(values) => values.iter().map(|v| v.to_string()).collect(),
            Choices::Remotes => service.list_remotes().unwrap_or_default(),
        }
    }
}

/// The variable template and choices for a tag one of this module's
/// cycling rows dispatches - `magit--git-variable:choices`, read the same
/// way `remote_actions::cycle_for` is. `:fallback` (`branch.rebase` falls
/// back to `pull.rebase`, `branch.pushRemote` to `remote.pushDefault`) is
/// display-only in magit and skipped for the same reason it is there.
pub fn cycle_for(tag: u8) -> Option<(&'static str, Choices)> {
    Some(match tag {
        CYCLE_REBASE => ("branch.{}.rebase", Choices::Fixed(&["true", "false"])),
        CYCLE_PUSH_REMOTE => ("branch.{}.pushRemote", Choices::Remotes),
        CYCLE_PULL_REBASE => ("pull.rebase", Choices::Fixed(&["true", "false"])),
        CYCLE_REMOTE_PUSH_DEFAULT => ("remote.pushDefault", Choices::Remotes),
        CYCLE_AUTO_SETUP_MERGE => (
            "branch.autoSetupMerge",
            Choices::Fixed(&["always", "true", "false"]),
        ),
        CYCLE_AUTO_SETUP_REBASE => (
            "branch.autoSetupRebase",
            Choices::Fixed(&["always", "local", "remote", "never"]),
        ),
        _ => return None,
    })
}

pub fn variable_name(template: &str, branch: &str) -> String {
    template.replace("{}", branch)
}

/// `magit--read-branch-scope`: what `C` always asks first, prefilled with
/// the checked-out branch.
const PICK_BRANCH_STEPS: &[Step<dyn GitService, Current>] = &[Step {
    require_match: Match::Exact,
    prompt: "Configure branch (enter to confirm, esc to cancel):",
    items: Some(local_branch_step),
    initial: Some(|service, _, _| service.current_branch().unwrap_or_default()),
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `magit--read-branch-scope`'s own candidates: local branches only,
/// unlike `branch_step` below (used by rows that genuinely mean "any
/// branch, including a remote-tracking one").
fn local_branch_step<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    local_branch_candidates(service)
}

/// Magit reads the branch to rename (defaulting to the current one) and
/// then the new name. wagit's transient runs one input step per command, so
/// this renames the checked-out branch and asks only for the new name -
/// the case that is nearly always meant. The field starts on the existing
/// name, as Magit's does.
fn submit_rename(
    service: &dyn GitService,
    ctx: &Current,
    _opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    rename(service, &ctx.branch, text)
}

fn current_name(_service: &dyn GitService, ctx: &Current) -> String {
    ctx.branch.clone()
}

/// `x` here and `b` in the reset popup are one magit command,
/// `magit-branch-reset`: which branch to move, and then what to move it
/// onto. Both tables share this row rather than declaring it twice - in
/// magit it really is the same suffix appearing in two transients.
///
/// Both steps pick from the same candidates, since a branch can be reset to
/// any revision - including another branch, which is the common case.
pub(crate) const RESET_STEPS: &[Step<dyn GitService, Current>] = &[
    Step {
        require_match: Match::Exact,
        prompt: "Reset branch (enter to confirm, esc to cancel):",
        // `magit-read-local-branch`: only a local branch can be moved by
        // rewriting its ref, which is why this list is narrower than the
        // step below it - that one takes any revision.
        items: Some(local_branch_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::NonEmpty,
        prompt: "Reset it to (enter to confirm, esc to cancel):",
        items: Some(branch_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

pub(crate) fn branch_step<C>(
    service: &dyn GitService,
    _ctx: &C,
    _answers: &[String],
) -> Vec<String> {
    checkout_candidates(service)
}

/// `magit-branch-read-args`, which serves **both** create rows: the
/// starting point is read *first* and the name second
/// (`magit-branch-read-upstream-first` defaults to `t`, and only its nil
/// branch asks the other way round), and the only thing that varies is the
/// prompt each caller hands it - which `magit-read-starting-point` suffixes
/// with " starting at".
///
/// A `const fn` rather than two tables: in magit this is one function
/// taking the prompt as an argument, and a second copy of the identical
/// name step is the drift risk this repo already declines elsewhere
/// (`branch_step` reused by `reset_actions`, `merge_actions::strategies` by
/// `sequence_actions`). `Step::prompt_for` cannot do it either: it sees
/// the context and the answers so far, and which *row* is asking is
/// neither.
pub(crate) const fn create_steps<C>(
    starting_point_prompt: &'static str,
    default_start: crate::transient::InitialFn<dyn GitService, C>,
) -> [Step<dyn GitService, C>; 2] {
    [
        Step {
            require_match: Match::NonEmpty,
            prompt: starting_point_prompt,
            items: Some(starting_points),
            initial: Some(default_start),
            prompt_for: None,
            answered_by: None,
            answered_by_ctx: None,
            choices: None,
        },
        Step {
            require_match: Match::Free,
            prompt: "Name for new branch",
            items: Some(name_suggestions),
            initial: None,
            prompt_for: None,
            answered_by: None,
            answered_by_ctx: None,
            choices: None,
        },
    ]
}

/// `magit-read-string-ns "Spin off branch"` - a bare name read, with no
/// start point: the new branch always starts at the current one. `-ns`
/// is "no space", which magit uses to refuse a name git would too.
const SPINOFF_STEPS: &[Step<dyn GitService, Current>] = &[Step {
    require_match: Match::Free,
    prompt: "Spin off branch (enter to confirm, esc to cancel):",
    items: None,
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

const SPINOUT_STEPS: &[Step<dyn GitService, Current>] = &[Step {
    require_match: Match::Free,
    prompt: "Spin out branch (enter to confirm, esc to cancel):",
    items: None,
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `n`, magit's `magit-branch-create`.
const CREATE_STEPS: &[Step<dyn GitService, Current>] =
    &create_steps("Create branch starting at", default_starting_point);

/// `c`, magit's `magit-branch-and-checkout`.
const CREATE_AND_CHECKOUT_STEPS: &[Step<dyn GitService, Current>] = &create_steps(
    "Create and checkout branch starting at",
    default_starting_point,
);

/// `l`'s candidates - `magit-branch-checkout`'s own list, which is neither
/// `checkout_candidates` (that one offers every remote branch, and the
/// branch you are on) nor `local_branch_candidates`.
fn checkout_local_candidates<C>(
    service: &dyn GitService,
    _ctx: &C,
    _answers: &[String],
) -> Vec<String> {
    wagit_domain::branch::checkout_lists(service).candidates()
}

/// `l`'s one question. REQUIRE-MATCH is nil here - dumped, and load-bearing
/// rather than incidental: the third arm of the dwim exists *only* for an
/// answer no candidate matched, so a `Match::Exact` picker would make a new
/// branch unreachable through this row.
const CHECKOUT_LOCAL_STEPS: &[Step<dyn GitService, Current>] = &[Step {
    require_match: Match::Free,
    prompt: "Checkout branch (enter to confirm, esc to cancel):",
    items: Some(checkout_local_candidates),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `l`'s *second* question, asked only when the first answer named no
/// branch at all: `magit-read-starting-point "Create" <name>`.
///
/// A bare `Modal::Prompt` rather than a second element of
/// `CHECKOUT_LOCAL_STEPS`, and that is the engine question this row was
/// filed with. A `Step` can be skipped when an option already answers it
/// (`answered_by`), but not when an *earlier answer* makes it unnecessary -
/// and the fact that decides it here ("is this name already a branch?") is
/// a service read, which is exactly what the dispatch handler is holding
/// when it classifies. So the conditional read is expressed where the
/// condition is known, the same way `u`'s upstream prompt and `R`'s rename
/// prompt already are, and the engine needs no "ask only when" hook.
pub const CHECKOUT_START_POINT_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] = &[Step {
    require_match: Match::NonEmpty,
    prompt: "Create branch starting at (enter to confirm, esc to cancel):",
    items: Some(starting_points),
    initial: Some(default_starting_point),
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

fn starting_points<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    starting_point_candidates(service)
}

/// `magit-branch-read-args`' DEFAULT-START for a caller that has one -
/// `magit-read-starting-point` threads it into `(or default
/// (magit--default-starting-point))`, so it *replaces* the fallback rather
/// than being tried after it. `magit--cherry-spinoff-read-args` passes
/// `(magit-get-upstream-branch)`; the branch popup's own rows pass nil.
pub(crate) fn upstream_start<C>(service: &dyn GitService, ctx: &C, answers: &[String]) -> String {
    service
        .current_branch()
        .and_then(|branch| service.abbrev_ref(&format!("{branch}@{{upstream}}")))
        .unwrap_or_else(|| default_starting_point(service, ctx, answers))
}

/// `magit--default-starting-point`'s last resort. Its earlier clauses read
/// the branch, commit or stash *at point*, which a `Step` cannot reach -
/// it sees `&Env` and the answers so far, never the popup's `Ctx`. The
/// same narrowing `UPSTREAM_STEPS` records, and honest in the same way:
/// the prefill is editable, so nothing is unreachable, it is just not
/// offered.
fn default_starting_point<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> String {
    service.current_branch().unwrap_or_default()
}

fn name_suggestions<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> Vec<String> {
    answers
        .first()
        .map(|start| branch_name_suggestions(service, start))
        .unwrap_or_default()
}

fn submit_create(
    service: &dyn GitService,
    _ctx: &Current,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [start_point, name] = answers else {
        unreachable!("CREATE_STEPS asks for exactly two")
    };
    if start_point.is_empty() || name.is_empty() {
        return Ok(());
    }
    create(service, name, start_point)
}

/// `magit-read-upstream-branch`'s own candidates: every checkout candidate
/// except the branch being configured. Setting a branch's upstream to
/// itself is the one answer git refuses outright, and magit's reader
/// `(delete branch ...)`s it rather than offering it and failing.
fn upstream_candidates(
    service: &dyn GitService,
    ctx: &crate::modal::PromptCtx,
    answers: &[String],
) -> Vec<String> {
    let excluded = match ctx {
        crate::modal::PromptCtx::Upstream { branch, .. } => Some(branch.as_str()),
        _ => None,
    };
    branch_step(service, ctx, answers)
        .into_iter()
        .filter(|item| Some(item.as_str()) != excluded)
        .collect()
}

/// `u`'s "set" half: `magit-read-upstream-branch`'s own candidates are
/// `magit-list-branch-names` (local + remote-tracking, the same broad list
/// `RESET_STEPS`' second step uses) with the branch itself deleted.
///
/// That deletion **is** in this table now, via `upstream_candidates` above.
/// It used to be the caller's `exclude`, because `Step<Env>` saw the
/// service and the answers so far and never which branch the popup was
/// about - but `Step<Env, Ctx>` has seen the context since `a322a2ec9eb4`,
/// and the branch rides on the modal as
/// [`crate::modal::PromptCtx::Upstream`]. So the rule lives with the
/// candidates it applies to, and the engine no longer carries a general
/// EXCLUDE facility for this one caller.
pub(crate) const UPSTREAM_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Set upstream to (enter to confirm, esc to cancel):",
    items: Some(upstream_candidates),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `ctx` is the checked-out branch, which is what decides between moving a
/// ref and resetting hard - see `wagit_domain::branch::reset`.
pub(crate) fn submit_reset(
    service: &dyn GitService,
    ctx: &Current,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [branch, to] = answers else {
        unreachable!("RESET_STEPS asks for exactly two")
    };
    reset(service, branch, to, &ctx.branch)
}

/// `magit-update-default-branch`'s first branch: the default branch is
/// unchanged on the remote, so the question is which *upstream* name to
/// replace. Free text, as magit's own `read-string` is - there is no
/// candidate list behind it.
pub const REPLACE_UPSTREAM_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] = &[Step {
    require_match: Match::Free,
    prompt: "Name of upstream branches to replace",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: None,
    initial: None,
}];

/// Its second branch: no local record of the old default, so magit reads
/// one with `magit-read-other-local-branch`, whose default is `master`.
pub const OLD_DEFAULT_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Name of old default branch to be renamed",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: Some(|service, _ctx, _answers| {
        wagit_domain::branch::other_local_branch_candidates(service)
    }),
    initial: None,
}];

/// A `magit--git-variable:choices` row - see `Choices`/`cycle_for`. No
/// editor: a keypress both answers and runs it, same as
/// `remote_actions::cycle!`.
macro_rules! cycle {
    ($key:literal, $group:literal, $help:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: always,
            command: Command::Dispatch($tag),
        }
    };
}

/// The seven rows `magit-branch`'s own "Configure {branch}"/"Configure
/// repository defaults" groups carry, declared once and reused verbatim in
/// `CONFIGURE_ACTIONS` - both popups head those two groups with exactly
/// the same text (`(concat "Configure " branch)`, and the static
/// "Configure repository defaults"), unlike the remote popup's Variables
/// vs. Configure split, so unlike `remote_actions::variable!` these rows
/// don't need a `$group` parameter at all.
/// `magit-branch.<branch>.description`:
///
/// ```elisp
/// :class 'magit--git-variable :transient nil
/// :variable "branch.%s.description"
/// (magit-run-git-with-editor "branch" "--edit-description" branch)
/// ```
///
/// **The one `magit--git-variable` row here that is not an infix.**
/// `:transient nil` closes the popup, where the notes popup's four
/// `[Configure …]` rows leave theirs open - and it is the only one whose
/// value is free text rather than a fixed set, which is why it opens a
/// real editor instead of cycling.
const ROW_DESCRIPTION: TransientAction<dyn GitService, Current, GitError> = TransientAction {
    key: "d",
    group: "Configure {}",
    help: "description",
    available: always,
    enabled: always,
    command: Command::Terminal(&Command::Immediate(edit_description)),
};

fn edit_description(
    service: &dyn GitService,
    branch: &Current,
    _opts: &crate::transient::Options,
) -> Result<(), GitError> {
    // A detached HEAD has no branch to describe, and magit's own scope is
    // nil there.
    if branch.branch.is_empty() {
        return Ok(());
    }
    service.edit_branch_description(&branch.branch)
}
const ROW_UPSTREAM: TransientAction<dyn GitService, Current, GitError> = TransientAction {
    key: "u",
    group: "Configure {}",
    help: "merge/remote",
    available: always,
    enabled: always,
    command: Command::Dispatch(TOGGLE_UPSTREAM),
};
const ROW_REBASE: TransientAction<dyn GitService, Current, GitError> =
    cycle!("r", "Configure {}", "branch.{}.rebase", CYCLE_REBASE);
const ROW_PUSH_REMOTE: TransientAction<dyn GitService, Current, GitError> = cycle!(
    "p",
    "Configure {}",
    "branch.{}.pushRemote",
    CYCLE_PUSH_REMOTE
);
const ROW_PULL_REBASE: TransientAction<dyn GitService, Current, GitError> = cycle!(
    "R",
    "Configure repository defaults",
    "pull.rebase",
    CYCLE_PULL_REBASE
);
const ROW_REMOTE_PUSH_DEFAULT: TransientAction<dyn GitService, Current, GitError> = cycle!(
    "P",
    "Configure repository defaults",
    "remote.pushDefault",
    CYCLE_REMOTE_PUSH_DEFAULT
);
const ROW_UPDATE_DEFAULT_BRANCH: TransientAction<dyn GitService, Current, GitError> =
    TransientAction {
        key: "B",
        group: "Configure repository defaults",
        help: "Update default branch",
        available: always,
        enabled: always,
        command: Command::Dispatch(UPDATE_DEFAULT_BRANCH),
    };

pub const ACTIONS: &[TransientAction<dyn GitService, Current, GitError>] = &[
    // Magit heads this column with a *dynamic* description - "Configure "
    // plus the branch name - which is exactly what the transient's `{}`
    // subject substitution renders, the same mechanism the push popup uses.
    ROW_DESCRIPTION,
    ROW_UPSTREAM,
    ROW_REBASE,
    ROW_PUSH_REMOTE,
    TransientAction {
        key: "b",
        group: "Checkout",
        help: "branch/revision",
        available: always,
        enabled: |_| true,
        command: Command::NeedsSelection {
            prompt: "Checkout branch or revision (enter to confirm, esc to cancel):",
            items: checkout_candidates,
            require_match: Match::NonEmpty,
            on_submit: submit_checkout,
        },
    },
    TransientAction {
        key: "l",
        group: "Checkout",
        help: "local branch",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: CHECKOUT_LOCAL,
            steps: CHECKOUT_LOCAL_STEPS,
        },
    },
    TransientAction {
        key: "c",
        group: "",
        help: "new branch",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: CREATE_AND_CHECKOUT_STEPS,
            on_submit: submit_create_and_checkout,
        },
    },
    TransientAction {
        key: "s",
        group: "",
        help: "new spin-off",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: SPINOFF,
            steps: SPINOFF_STEPS,
        },
    },
    TransientAction {
        key: "n",
        group: "Create",
        help: "new branch",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: CREATE_STEPS,
            on_submit: submit_create,
        },
    },
    TransientAction {
        key: "S",
        group: "Create",
        help: "new spin-out",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: SPINOUT,
            steps: SPINOUT_STEPS,
        },
    },
    // Always re-prompts for a branch - see `OPEN_CONFIGURE`'s own docs.
    TransientAction {
        key: "C",
        group: "Do",
        help: "configure...",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: OPEN_CONFIGURE,
            steps: PICK_BRANCH_STEPS,
        },
    },
    TransientAction {
        key: "m",
        group: "Do",
        help: "rename",
        available: always,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: "Rename the current branch to (enter to confirm, esc to cancel):",
            initial: current_name,
            on_submit: submit_rename,
        },
    },
    TransientAction {
        key: "x",
        group: "Do",
        help: "reset",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: RESET_STEPS,
            on_submit: submit_reset,
        },
    },
    // `magit-branch-delete` asks up to two questions - the set, then
    // whether to force past unmerged work - and both are the session's to
    // open, so the row hands its answer back rather than running (#131).
    TransientAction {
        key: "k",
        group: "Do",
        help: "delete",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: DELETE,
            steps: DELETE_STEPS,
        },
    },
    ROW_PULL_REBASE,
    ROW_REMOTE_PUSH_DEFAULT,
    ROW_UPDATE_DEFAULT_BRANCH,
];

/// `magit-branch-configure`'s own layout: the same seven rows as `b`'s own
/// Configure columns (`ROW_*`, unchanged - both popups head those two
/// groups with identical text), plus a third group neither the branch nor
/// the remote popup's top level carries at all.
pub const CONFIGURE_ACTIONS: &[TransientAction<dyn GitService, Current, GitError>] = &[
    ROW_DESCRIPTION,
    ROW_UPSTREAM,
    ROW_REBASE,
    ROW_PUSH_REMOTE,
    ROW_PULL_REBASE,
    ROW_REMOTE_PUSH_DEFAULT,
    ROW_UPDATE_DEFAULT_BRANCH,
    cycle!(
        "a m",
        "Configure branch creation",
        "branch.autoSetupMerge",
        CYCLE_AUTO_SETUP_MERGE
    ),
    cycle!(
        "a r",
        "Configure branch creation",
        "branch.autoSetupRebase",
        CYCLE_AUTO_SETUP_REBASE
    ),
];
