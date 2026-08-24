//! The `d`/Diff transient's tables, ported from a real Doom Magit's
//! `magit-diff` layout (dumped, not recalled - keys, order and wording all
//! come from `transient--layout` plus each infix's own definition).
//!
//! **Every row here hands a tag back rather than running a job.** A diff
//! *reads*, and what it produces is a buffer - which is the session's
//! business, not a worker's. That is what `Command::Dispatch`/`DispatchSteps`
//! are for, and why this table has no `Immediate` rows at all.
//!
//! The switches are magit's thirteen, in magit's three columns. Three run
//! - `-U` context lines and the `-w`/`-b` whitespace pair - because those
//! have real equivalents in imara-diff; the rest need machinery wagit has
//! not got, and `-x` will stay dimmed forever, because no external diff
//! driver is ever involved (see `-x`'s note below).

use crate::transient::{Command, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::branch::checkout_candidates;
use wagit_domain::service::prelude::*;

/// Tags this popup hands back to `App`. Meaningful only against
/// `Modal::Diff`, like every other table's tags.
pub const DIFF_RANGE: u8 = 1;
pub const DIFF_UNSTAGED: u8 = 2;
pub const DIFF_STAGED: u8 = 3;
pub const DIFF_WORKTREE: u8 = 4;
pub const SHOW_COMMIT: u8 = 5;
pub const SHOW_STASH: u8 = 6;

macro_rules! dimmed {
    ($key:literal, $label:literal, $group:literal) => {
        Switch {
            key: $key,
            label: $label,
            enabled: false,
            group: $group,
        }
    };
}

pub const SWITCHES: &[Switch] = &[
    dimmed!("--", "Limit to files", "Limit arguments"),
    dimmed!(
        "-i",
        "Ignore submodules (--ignore-submodules=)",
        "Limit arguments"
    ),
    // The two wagit can answer: whitespace is folded away when deciding
    // whether lines differ, and the lines are still printed as written.
    Switch {
        key: "-b",
        label: "Ignore whitespace changes (--ignore-space-change)",
        enabled: true,
        group: "Limit arguments",
    },
    Switch {
        key: "-w",
        label: "Ignore all whitespace (--ignore-all-space)",
        enabled: true,
        group: "Limit arguments",
    },
    // The one switch of magit's thirteen wagit can apply: imara-diff's
    // `UnifiedDiffConfig` takes a context length, so this is a real
    // argument rather than a `git diff` flag with no equivalent here.
    Switch {
        key: "-U",
        label: "Context lines (-U)",
        enabled: true,
        group: "Context arguments",
    },
    dimmed!(
        "-W",
        "Show surrounding functions (--function-context)",
        "Context arguments"
    ),
    dimmed!("-A", "Diff algorithm (--diff-algorithm=)", "Tune arguments"),
    dimmed!("-X", "Diff merges (--diff-merges=)", "Tune arguments"),
    dimmed!("-M", "Detect renames (-M)", "Tune arguments"),
    dimmed!("-C", "Detect copies (-C)", "Tune arguments"),
    // Permanently dimmed rather than omitted: magit needs it because its
    // diff buffers honour `diff.external` (a difftastic config turns one
    // into output magit can't section at all). wagit's diffs come from
    // gix, so there is no external driver to disallow.
    dimmed!(
        "-x",
        "Disallow external diff drivers (--no-ext-diff)",
        "Tune arguments"
    ),
    dimmed!("-s", "Show stats (--stat)", "Tune arguments"),
    dimmed!("=g", "Show signature (--show-signature)", "Tune arguments"),
];

/// `-U` reads a value, as `transient-option` does.
pub const VALUE_OPTIONS: &[&str] = &["-U"];

/// The popup's switches as the arguments a diff buffer reads with.
///
/// Kept apart from the status sections' own set, exactly as magit keeps
/// `magit-diff-arguments` and `magit-diff-section-arguments` apart - which
/// is why `status()` still reads at the default and only
/// `status_with`/the diff entry points take these.
pub fn args_from(options: &crate::transient::Options) -> wagit_domain::types::DiffArgs {
    wagit_domain::types::DiffArgs {
        context: options
            .value("-U")
            .and_then(|text| text.parse().ok())
            .unwrap_or(DEFAULT_CONTEXT),
        // `-w` wins when both are on, as git's xdiff tests
        // `XDF_IGNORE_WHITESPACE` first - ignoring all whitespace subsumes
        // ignoring changes in its amount.
        whitespace: if options.contains("-w") {
            wagit_domain::types::Whitespace::IgnoreAll
        } else if options.contains("-b") {
            wagit_domain::types::Whitespace::IgnoreChange
        } else {
            wagit_domain::types::Whitespace::Significant
        },
    }
}

/// The inverse of [`args_from`]: `D` opens seeded from the showing
/// buffer's arguments rather than from the defaults, as `L` does.
///
/// Three lines leaves `-U` *unset*, because that is git's implicit default
/// and magit's diff arguments do not name it: `magit-diff-mode` and
/// `magit-revision-mode` both default to `("--stat" "--no-ext-diff")`.
/// An absent `-U` and an explicit `-U3` produce the same diff, so nothing
/// is lost by not distinguishing them - and the row stops claiming to hold
/// a value magit never put there.
pub fn options_from(args: &wagit_domain::types::DiffArgs) -> crate::transient::Options {
    let mut options = crate::transient::Options::new();
    if args.context != DEFAULT_CONTEXT {
        options.set("-U", &args.context.to_string());
    }
    match args.whitespace {
        wagit_domain::types::Whitespace::IgnoreAll => options.enable("-w"),
        wagit_domain::types::Whitespace::IgnoreChange => options.enable("-b"),
        wagit_domain::types::Whitespace::Significant => {}
    }
    options
}

/// Git's own, which magit does not override.
const DEFAULT_CONTEXT: u32 = 3;

fn always(_ctx: &()) -> bool {
    true
}
fn never(_ctx: &()) -> bool {
    false
}

/// A row magit has that wagit can't run yet, listed in place and dimmed.
fn unavailable(
    _service: &dyn GitService,
    _ctx: &(),
    _opts: &crate::transient::Options,
) -> Result<(), GitError> {
    Ok(())
}

fn revisions(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    checkout_candidates(service)
}

fn stashes(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    service
        .list_stashes()
        .unwrap_or_default()
        .iter()
        .map(|stash| format!("stash@{{{}}}", stash.index))
        .collect()
}

/// Magit reads one range spec here ("main..feature", or a bare revision).
const RANGE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Diff for range (a..b, or a revision to diff against HEAD):",
    items: Some(revisions),
    initial: None,
    prompt_for: None,
    answered_by: None,
    choices: None,
}];

const COMMIT_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Show commit (enter to confirm, esc to cancel):",
    items: Some(revisions),
    initial: None,
    prompt_for: None,
    answered_by: None,
    choices: None,
}];

const STASH_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Show stash (enter to confirm, esc to cancel):",
    items: Some(stashes),
    initial: None,
    prompt_for: None,
    answered_by: None,
    choices: None,
}];

macro_rules! placeholder {
    ($key:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: "Actions",
            help: $help,
            available: always,
            enabled: never,
            command: Command::Immediate(unavailable),
        }
    };
}

macro_rules! tagged {
    ($key:literal, $help:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: "Actions",
            help: $help,
            available: always,
            enabled: |_| true,
            command: Command::Dispatch($tag),
        }
    };
    ($key:literal, $help:literal, $tag:expr, $steps:expr) => {
        TransientAction {
            key: $key,
            group: "Actions",
            help: $help,
            available: always,
            enabled: |_| true,
            command: Command::DispatchSteps {
                tag: $tag,
                steps: $steps,
            },
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, (), GitError>] = &[
    // `d` Dwim diffs whatever is at point, which for a commit is what RET
    // already does and for a file row is a diff wagit can't yet limit to
    // one path (the `--` switch above). Dimmed until it can mean something
    // more than a second spelling of another row.
    placeholder!("d", "Dwim"),
    tagged!("r", "Diff range", DIFF_RANGE, RANGE_STEPS),
    // `p` diffs two arbitrary filesystem paths, which has no equivalent in
    // a gix tree diff.
    placeholder!("p", "Diff paths"),
    tagged!("u", "Diff unstaged", DIFF_UNSTAGED),
    tagged!("s", "Diff staged", DIFF_STAGED),
    tagged!("w", "Diff worktree", DIFF_WORKTREE),
    tagged!("c", "Show commit", SHOW_COMMIT, COMMIT_STEPS),
    tagged!("t", "Show stash", SHOW_STASH, STASH_STEPS),
];
