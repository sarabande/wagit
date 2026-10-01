//! `magit-remote`, opened with `M`. Its layout, dumped at
//! `transient-default-level 4`:
//!
//! ```text
//! [Variables]                       (only with a current remote)
//!   u  remote.<remote>.url          U  remote.<remote>.fetch
//!   s  remote.<remote>.pushurl      S  remote.<remote>.push
//!   O  remote.<remote>.tagOpt       h  remote.<remote>.followRemoteHEAD
//! [Arguments for add]
//!   -f  Fetch after add   -f
//! [Actions]
//!   a  Add                   C  Configure...            d u  Update default branch
//!   r  Rename                p  Prune stale branches
//!   k  Remove                P  Prune stale refspecs
//! ```
//!
//! **The Variables group is conditional, and on the *current branch's*
//! remote rather than a remote at point.** Its `:if` is
//! `(and magit-remote-direct-configure (transient-scope))`, and the prefix's
//! scope is `(magit-get-current-remote)` - so the group is absent in a
//! repository with no remote configured, and present otherwise. That is
//! `available`, gated on `Ctx`.
//!
//! Every one of those six rows writes the variable it names. Their labels
//! are the variable name with the remote filled in (`magit--git-variable`'s
//! `transient-format-description` returns `(oref obj variable)`), which is
//! why they carry `{}` - the transient's subject substitution, the same
//! mechanism that heads the push popup "Push main to".
//!
//! **Each row is `Command::DispatchInput`, not `NeedsInput`, because a
//! `magit--git-variable` is a transient *infix* - and `transient.el`'s own
//! `transient--make-predicate-map` sends every infix whose suffix leaves
//! `:transient` unbound (which is every subclass of `magit--git-variable`,
//! confirmed against `magit-transient.el`'s own class definitions) to
//! `transient--do-stay`.** Routing the write through
//! `App::dispatch_from_modal` (see `variable_for`) rather than straight to
//! a worker is what lets the popup stay open after one: the same row,
//! pressed again, reopens on whatever it just wrote, because the prefill
//! (`current_value`) reads fresh off the CLI every time. `DispatchInput`
//! rather than `DispatchSteps`/`Steps` specifically because its `initial`
//! is `Ctx`-aware, unlike `Step::initial` - see `variable_name`'s own docs
//! for why that matters here.
//!
//! `C` is `magit-remote-configure`, the same six rows in a sub-popup headed
//! "Configure <remote>" (`CONFIGURE_ACTIONS`) rather than "Variables" -
//! Magit reuses one suffix command across both layouts, which is why the
//! row bodies (tag, steps) are declared once and only the surrounding
//! `TransientAction` (key/group/help) is written twice, the same split
//! `RESET_STEPS` already makes between the branch and reset popups.
//! **Read from the source, not assumed: `C` always re-prompts for which
//! remote to configure**, even when opened from inside `magit-remote` with
//! one already scoped - `magit-remote-configure`'s own `interactive` spec
//! only reuses the ambient scope when `transient-current-command` is *not*
//! `magit-remote`, which it always is here.
//!
//! `d u` is the first two-keystroke row in wagit, and the reason the
//! transient engine learned prefix keys.

use crate::transient::{Command, Match, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

pub const SWITCHES: &[Switch] = &[Switch {
    key: "-f",
    label: "Fetch after add",
    enabled: true,
    group: "Arguments for add",
}];

/// `magit-remote`'s prefix `:value '("-f")`: fetching after adding starts
/// on.
pub const DEFAULTS: &[&str] = &["-f"];

/// The current branch's remote, which is what magit passes as the
/// transient's scope. `None` in a repository with none configured, and the
/// Variables group is then absent entirely.
pub type Ctx = Option<String>;

fn always(_ctx: &Ctx) -> bool {
    true
}
fn has_remote(ctx: &Ctx) -> bool {
    ctx.is_some()
}

fn remotes<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    service.list_remotes().unwrap_or_default()
}

pub const VAR_URL: u8 = 1;
pub const VAR_FETCH: u8 = 2;
pub const VAR_PUSHURL: u8 = 3;
pub const VAR_PUSH: u8 = 4;
pub const CYCLE_TAGOPT: u8 = 5;
pub const CYCLE_FOLLOW_HEAD: u8 = 6;
/// `C`: always re-prompts for a remote, then opens `CONFIGURE_ACTIONS` on
/// whichever one was picked.
pub const OPEN_CONFIGURE: u8 = 7;
/// `d u`, `magit-update-default-branch` - the same command the branch
/// popup's `B` runs, so both rows dispatch it and one handler serves both.
pub const UPDATE_DEFAULT_BRANCH: u8 = 8;
/// `P`, `magit-remote-prune-refspecs`, which reads its remote first and
/// then decides what to ask - see `App::begin_prune_refspecs`.
pub const PRUNE_REFSPECS: u8 = 9;

/// The variable template (with `{}` for the remote) and whether it writes
/// `--global`, for a tag one of this module's *free-text* rows dispatches.
/// Consulted by `App::dispatch_from_modal` rather than closed over in an
/// `on_submit`, which is what lets the write leave the popup open - see the
/// module docs.
pub fn variable_for(tag: u8) -> Option<(&'static str, bool)> {
    Some(match tag {
        VAR_URL => ("remote.{}.url", false),
        VAR_FETCH => ("remote.{}.fetch", false),
        VAR_PUSHURL => ("remote.{}.pushurl", false),
        VAR_PUSH => ("remote.{}.push", false),
        _ => return None,
    })
}

/// The variable template, its fixed choices, and whether it writes
/// `--global`, for a tag one of this module's *cycling* rows dispatches -
/// `magit--git-variable:choices`, not the plain `magit--git-variable` the
/// four free-text rows above are. Also consulted by
/// `App::dispatch_from_modal`, the same reason `variable_for` is: cycling
/// still has to leave the popup open, and still needs the popup's own
/// `Ctx` rather than `service.current_remote()` for the same reason
/// `current_value` does.
pub fn cycle_for(tag: u8) -> Option<(&'static str, &'static [&'static str], bool)> {
    Some(match tag {
        CYCLE_TAGOPT => ("remote.{}.tagOpt", &["--no-tags", "--tags"], false),
        CYCLE_FOLLOW_HEAD => (
            "remote.{}.followRemoteHEAD",
            &["create", "always", "warn"],
            false,
        ),
        _ => return None,
    })
}

/// `magit--read-remote-scope`: what `C` always asks first, prefilled with
/// the current remote the way `magit-read-remote`'s own default does.
const PICK_REMOTE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Configure remote (enter to confirm, esc to cancel):",
    items: Some(remotes),
    initial: Some(|service, _, _| service.current_remote().unwrap_or_default()),
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

const ADD_STEPS: &[Step<dyn GitService, Ctx>] = &[
    Step {
        require_match: Match::Free,
        prompt: "Add remote (enter to confirm, esc to cancel):",
        items: None,
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::Free,
        prompt: "Remote url (enter to confirm, esc to cancel):",
        items: None,
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

const RENAME_STEPS: &[Step<dyn GitService, Ctx>] = &[
    Step {
        require_match: Match::Exact,
        prompt: "Rename remote (enter to confirm, esc to cancel):",
        items: Some(remotes),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::Free,
        prompt: "Rename to (enter to confirm, esc to cancel):",
        items: None,
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

const REMOVE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Delete remote (enter to confirm, esc to cancel):",
    items: Some(remotes),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `magit-read-remote "Prune refspecs of remote"`.
pub const PRUNE_REFSPECS_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Prune refspecs of remote (enter to confirm, esc to cancel):",
    items: Some(remotes),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

const PRUNE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Prune stale branches of (enter to confirm, esc to cancel):",
    items: Some(remotes),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

fn submit_add(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [name, url] = answers else {
        unreachable!("ADD_STEPS asks for exactly two")
    };
    service.add_remote(name, url, opts.contains("-f"))
}

fn submit_rename(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [from, to] = answers else {
        unreachable!("RENAME_STEPS asks for exactly two")
    };
    service.rename_remote(from, to)
}

fn submit_remove(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [name] = answers else {
        unreachable!("REMOVE_STEPS asks for exactly one")
    };
    service.remove_remote(name)
}

fn submit_prune(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [name] = answers else {
        unreachable!("PRUNE_STEPS asks for exactly one")
    };
    service.prune_remote(name)
}

/// The variable a row edits, with the popup's remote filled in - `ctx`,
/// *not* `service.current_remote()`: `C`'s sub-popup can be scoped to a
/// remote that isn't the branch's current one, which is the entire reason
/// it re-prompts (see the module docs), so reading `current_remote()` here
/// would show the wrong remote's value the moment the two diverge.
pub fn variable_name(template: &str, ctx: &Ctx) -> String {
    template.replace("{}", ctx.as_deref().unwrap_or_default())
}

/// What the variable already holds, which the editor opens on - transient's
/// own behaviour, and what makes editing one not a blind overwrite.
fn current_value(service: &dyn GitService, ctx: &Ctx, template: &'static str) -> String {
    service
        .config_string(&variable_name(template, ctx))
        .unwrap_or_default()
}

/// A `magit--git-variable` row: labelled by its variable name with the
/// remote substituted, and answered by an editor that opens holding the
/// variable's current value. `DispatchInput`, not `NeedsInput` - the popup
/// has to stay open after writing, the way every transient infix does (see
/// the module docs) - and not `Steps`/`DispatchSteps` either, since those
/// can't give `initial` the `Ctx` this needs to read the *right* remote.
///
/// Magit *displays* the value beside the name as well; wagit shows the
/// name alone, its row labels being static text with one substitution.
/// Called once per popup the row appears in - `M` heads it "Variables",
/// `C`'s sub-popup "Configure {}" - so `$group` is a parameter rather than
/// baked in, the same split `RESET_STEPS` makes between two popups' rows.
macro_rules! variable {
    ($key:literal, $group:literal, $name:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $name,
            available: has_remote,
            enabled: has_remote,
            command: Command::DispatchInput {
                tag: $tag,
                prompt: "Set variable (empty to unset)",
                initial: |service, ctx| current_value(service, ctx, $name),
            },
        }
    };
}

/// A `magit--git-variable:choices` row: no editor at all, since a keypress
/// both is the answer and runs it - `cycle_for` does the read/advance/write
/// (see its own docs), so this needs nothing but `Command::Dispatch`. Same
/// `$group` parameterisation as `variable!`, for the same reason.
macro_rules! cycle {
    ($key:literal, $group:literal, $name:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $name,
            available: has_remote,
            enabled: has_remote,
            command: Command::Dispatch($tag),
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    variable!("u", "Variables", "remote.{}.url", VAR_URL),
    variable!("U", "Variables", "remote.{}.fetch", VAR_FETCH),
    variable!("s", "Variables", "remote.{}.pushurl", VAR_PUSHURL),
    variable!("S", "Variables", "remote.{}.push", VAR_PUSH),
    cycle!("O", "Variables", "remote.{}.tagOpt", CYCLE_TAGOPT),
    cycle!(
        "h",
        "Variables",
        "remote.{}.followRemoteHEAD",
        CYCLE_FOLLOW_HEAD
    ),
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Add",
        available: always,
        enabled: always,
        command: Command::Steps {
            steps: ADD_STEPS,
            on_submit: submit_add,
        },
    },
    TransientAction {
        key: "r",
        group: "Actions",
        help: "Rename",
        available: always,
        enabled: always,
        command: Command::Steps {
            steps: RENAME_STEPS,
            on_submit: submit_rename,
        },
    },
    TransientAction {
        key: "k",
        group: "Actions",
        help: "Remove",
        available: always,
        enabled: always,
        command: Command::Steps {
            steps: REMOVE_STEPS,
            on_submit: submit_remove,
        },
    },
    // `magit-remote-configure` is the same six variables in a sub-transient,
    // always reached by re-prompting for which remote - see the module
    // docs for why the ambient scope isn't reused.
    TransientAction {
        key: "C",
        group: "Actions",
        help: "Configure...",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: OPEN_CONFIGURE,
            steps: PICK_REMOTE_STEPS,
        },
    },
    TransientAction {
        key: "p",
        group: "Actions",
        help: "Prune stale branches",
        available: always,
        enabled: always,
        command: Command::Steps {
            steps: PRUNE_STEPS,
            on_submit: submit_prune,
        },
    },
    // `magit-remote-prune-refspecs`: config surgery, and what it asks
    // depends on what it finds - so the row reads a remote and hands the
    // rest back to the session.
    TransientAction {
        key: "P",
        group: "Actions",
        help: "Prune stale refspecs",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: PRUNE_REFSPECS,
            steps: PRUNE_REFSPECS_STEPS,
        },
    },
    // Two keystrokes, and the row that motivated prefix keys in the
    // transient engine. The same `magit-update-default-branch` the branch
    // popup's `B` runs - one implementation, both rows.
    TransientAction {
        key: "d u",
        group: "Actions",
        help: "Update default branch",
        available: always,
        enabled: always,
        command: Command::Dispatch(UPDATE_DEFAULT_BRANCH),
    },
];

/// `magit-remote-configure`'s own layout: the same six rows as `M`'s
/// Variables group, headed "Configure {}" instead - the group is the only
/// thing that differs, so the row bodies (tag, steps) are the shared
/// `variable!` invocations above and only the surrounding
/// `TransientAction` is written again.
pub const CONFIGURE_ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    variable!("u", "Configure {}", "remote.{}.url", VAR_URL),
    variable!("U", "Configure {}", "remote.{}.fetch", VAR_FETCH),
    variable!("s", "Configure {}", "remote.{}.pushurl", VAR_PUSHURL),
    variable!("S", "Configure {}", "remote.{}.push", VAR_PUSH),
    cycle!("O", "Configure {}", "remote.{}.tagOpt", CYCLE_TAGOPT),
    cycle!(
        "h",
        "Configure {}",
        "remote.{}.followRemoteHEAD",
        CYCLE_FOLLOW_HEAD
    ),
];
