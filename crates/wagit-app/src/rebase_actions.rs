//! `magit-rebase`, opened with `r`. Dumped at `transient-default-level 4`:
//!
//! ```text
//! [Arguments]                    :if-not in-progress
//!   -k Keep empty commits          -a Autosquash
//!   -r Rebase merges               -A Autostash
//!   -u Update branches             -i Interactive
//!   -d Use author date as …        -h Disable hooks
//!   -t Use current time as …
//! [Rebase {} onto]               :if-not in-progress
//!   p pushRemote   u upstream   e elsewhere
//! [Rebase]                       :if-not in-progress
//!   i interactively   m to modify a commit   f to autosquash
//!   s a subset        w to reword a commit
//!                     k to remove a commit
//! [Actions]                      :if in-progress
//!   r Continue   s Skip   e Edit   a Abort
//! ```
//!
//! **Three rows the layout dump shows are absent here, and magit is what
//! drops all three.** `-p` "Preserve merges" carries
//! `:if (magit-git-version< "2.33.0")`, which any current git is past;
//! `magit:--gpg-sign` and `magit:--signoff` are levels 5 and 6 against
//! Doom's default 4. None of the three is a wagit decision. (`-u` "Update
//! branches" is the mirror image - `:if (magit-git-version>= "2.38.0")`,
//! so it *is* shown here.)
//!
//! **Every row runs.** `i`/`m`/`w`/`k` were dim for as long as wagit had
//! nowhere to put a todo editor; they are all `magit-rebase-interactive-1`
//! with different arguments, and `wagit_domain::rebase` is that function.
//! What separates the four here is two of its optional arguments:
//!
//! * **`editor`** - `i` passes none, so the todo is the user's to edit and
//!   the terminal goes with it. The other three point
//!   `GIT_SEQUENCE_EDITOR` at wagit itself, which rewrites one `pick` into
//!   `edit`/`reword`/`noop` and exits. Only `w` takes the terminal with
//!   it, because rewording *is* opening a message editor where stopping on
//!   a commit and dropping one are not.
//! * **`confirm`** - `k` alone passes it non-nil, so it reaches
//!   `magit-log-select` every time; the other three go straight to git
//!   when point is already on a commit. All four are plain
//!   `Command::Dispatch` now and the branch is `dispatch::rebase`'s
//!   `confirms()`, because the else-side opens a *buffer* (#121/#122)
//!   rather than a step. `Command::StepsUnless` existed for this one
//!   distinction and was deleted with it.
//!
//! **All four hand back rather than running.**
//! `magit-rebase-interactive-1` has two more questions to ask once the
//! commit is known - `magit-rebase-interactive-assert`'s published-commits
//! confirmation and its merge-in-range `magit-read-char-case` - and a
//! worker has no screen to ask them on. Which of the two applies is
//! `wagit_domain::rebase::questions`; asking them, and picking the slot
//! the eventual job goes out through, is `app::dispatch::rebase`.
//!
//! `GIT_SEQUENCE_EDITOR=true` is still set on the rebases that name a
//! *target* rather than a commit (`p`/`u`/`e`/`s`) because **`--autosquash`
//! implies an interactive rebase in git** - the todo list only needs
//! accepting, and without it an autosquash launches `$EDITOR` inside
//! wagit's alternate screen.

use crate::transient::{Command, Match, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::RebaseOptions;
use wagit_domain::service::prelude::*;

/// Whether a rebase is half-finished, and what point was on when the
/// popup opened - the same pair the cherry popups' `Sequencing` carries,
/// and resolved at the same moment: magit resolves `:if-not
/// magit-rebase-in-progress-p` and reads `magit-commit-at-point` when the
/// transient is set up.
///
/// `commit` is **not** `magit-branch-or-commit-at-point`, which the
/// cherry rows use. `magit-rebase-interactive`'s `interactive` spec reads
/// `magit-commit-at-point`, and the difference is load-bearing here: a
/// rebase is told where to start by revision, and naming a branch instead
/// would rebase from wherever that branch's tip happens to be.
#[derive(Clone, Default)]
pub struct Rebasing {
    pub in_progress: bool,
    pub commit: Option<String>,
}

pub type Ctx = Rebasing;

fn idle(ctx: &Ctx) -> bool {
    !ctx.in_progress
}
fn running(ctx: &Ctx) -> bool {
    ctx.in_progress
}

const ARGUMENTS: &[Switch] = &[
    Switch {
        key: "-k",
        label: "Keep empty commits",
        enabled: true,
        group: "Arguments",
    },
    // `--rebase-merges[=(rebase-cousins|no-rebase-cousins)]` (#79). Its
    // reader is `magit-rebase-merges-select-mode`, a `magit-read-char-case`
    // forced between exactly two answers - not `transient-read-number-N+`
    // or a bare `completing-read` with `:allow-empty t`, which is what the
    // ticket that filed this assumed and what `d`'s `-M`/`-C` actually use.
    // There is no third, bare-flag answer reachable through the popup at
    // all; see `wagit_domain::service::RebaseMerges`'s own doc for the
    // reading that established it. So this is a live `ValueReader` row,
    // the same shape `-i --ignore-submodules=` already uses (#71).
    Switch {
        key: "-r",
        label: "Rebase merges",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-u",
        label: "Update branches",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-d",
        label: "Use author date as committer date",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-t",
        label: "Use current time as author date",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-a",
        label: "Autosquash",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-A",
        label: "Autostash",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-i",
        label: "Interactive",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-h",
        label: "Disable hooks",
        enabled: true,
        group: "Arguments",
    },
];

/// `magit-rebase`'s prefix `:value '("--autostash")`.
pub const DEFAULTS: &[&str] = &["-A"];

/// `-r`'s two answers, in `magit-rebase-merges-select-mode`'s own
/// `?n`-then-`?r` order.
pub const REBASE_MERGES: &[&str] = &["no-rebase-cousins", "rebase-cousins"];

fn rebase_merges_choices(_service: &dyn GitService) -> Vec<String> {
    REBASE_MERGES.iter().map(|s| s.to_string()).collect()
}

pub const VALUE_OPTIONS: &[&str] = &["-r"];

pub const VALUE_READERS: &[crate::transient::ValueReader<dyn GitService>] =
    &[crate::transient::ValueReader {
        chord: "-r",
        items: rebase_merges_choices,
        default: None,
        require_match: true,
        always_read: false,
    }];

fn rebase_merges_from_str(value: &str) -> Option<wagit_domain::service::RebaseMerges> {
    use wagit_domain::service::RebaseMerges;
    match value {
        "no-rebase-cousins" => Some(RebaseMerges::NoRebaseCousins),
        "rebase-cousins" => Some(RebaseMerges::RebaseCousins),
        _ => None,
    }
}

/// The whole Arguments group is `:if-not magit-rebase-in-progress-p`, so
/// mid-rebase there are no switches at all - the same shape the merge and
/// sequencer popups take.
pub fn switches(in_progress: bool) -> &'static [Switch] {
    if in_progress { &[] } else { ARGUMENTS }
}

pub(crate) fn options_from<'a>(opts: &Options, onto: &'a str) -> RebaseOptions<'a> {
    RebaseOptions {
        keep_empty: opts.contains("-k"),
        update_refs: opts.contains("-u"),
        committer_date_is_author_date: opts.contains("-d"),
        ignore_date: opts.contains("-t"),
        autosquash: opts.contains("-a"),
        autostash: opts.contains("-A"),
        no_verify: opts.contains("-h"),
        interactive: opens_the_todo(opts),
        rebase_merges: opts.value("-r").and_then(rebase_merges_from_str),
        onto,
    }
}

fn onto_push_remote(service: &dyn GitService, _ctx: &Ctx, opts: &Options) -> Result<(), GitError> {
    service.rebase(&options_from(opts, "@{push}"))
}

fn onto_upstream(service: &dyn GitService, _ctx: &Ctx, opts: &Options) -> Result<(), GitError> {
    service.rebase(&options_from(opts, "@{upstream}"))
}

fn branch_or_commit<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    wagit_domain::branch::checkout_candidates(service)
}

const ELSEWHERE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::NonEmpty,
    prompt: "Rebase onto (enter to confirm, esc to cancel):",
    items: Some(branch_or_commit),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// Magit's "a subset" reads the new base and then where to start replaying
/// from - `git rebase --onto NEWBASE START`.
const SUBSET_STEPS: &[Step<dyn GitService, Ctx>] = &[
    Step {
        require_match: Match::NonEmpty,
        prompt: "Rebase subset onto (enter to confirm, esc to cancel):",
        items: Some(branch_or_commit),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::NonEmpty,
        prompt: "Rebase commits after (enter to confirm, esc to cancel):",
        items: Some(branch_or_commit),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

const AUTOSQUASH_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::NonEmpty,
    prompt: "Autosquash onto (enter to confirm, esc to cancel):",
    items: Some(branch_or_commit),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

fn submit_elsewhere(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [onto] = answers else {
        unreachable!("ELSEWHERE_STEPS asks for exactly one")
    };
    service.rebase(&options_from(opts, onto))
}

fn submit_subset(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [newbase, start] = answers else {
        unreachable!("SUBSET_STEPS asks for exactly two")
    };
    service.rebase_subset(newbase, start, &options_from(opts, newbase))
}

fn submit_autosquash(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [target] = answers else {
        unreachable!("AUTOSQUASH_STEPS asks for exactly one")
    };
    service.rebase_autosquash(target)
}

fn skip(service: &dyn GitService, _ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    service.rebase_skip()
}
fn abort(service: &dyn GitService, _ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    service.rebase_abort()
}

/// Whether this press will open the todo list - `-i`, which is an
/// ordinary `git rebase` argument and so an ordinary switch. Off, the row
/// belongs on a worker like any other; on, git shows the user a todo and
/// needs the screen to do it.
fn opens_the_todo(options: &Options) -> bool {
    options.contains("-i")
}

fn edit_todo(service: &dyn GitService, _ctx: &Ctx, _opts: &Options) -> Result<(), GitError> {
    service.rebase_edit_todo()
}

/// The rebase popup's own tag space, read only while `Modal::Rebase` is
/// the open modal. All four rows hand back rather than running:
/// `magit-rebase-interactive-1` has two questions to ask once the commit
/// is known, and putting a question on screen is the session's job.
pub const INTERACTIVELY: u8 = 1;
pub const MODIFY: u8 = 2;
pub const REWORD: u8 = 3;
pub const REMOVE: u8 = 4;
/// `r r` Continue. It hands back rather than running because
/// `magit-rebase-continue` has a preamble in front of `--continue`: a
/// refusal on unstaged changes, and `magit-commit-amend-assert` on a
/// staged change over a published commit. A worker can do neither.
pub const CONTINUE: u8 = 5;

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    // Magit heads this column "Rebase <branch> onto"; `{}` is the subject
    // the popup opens with, as the push and pull popups already do.
    TransientAction {
        key: "p",
        group: "Rebase {} onto",
        help: "pushRemote",
        available: idle,
        enabled: idle,
        command: Command::TerminalIf(opens_the_todo, &Command::Immediate(onto_push_remote)),
    },
    TransientAction {
        key: "u",
        group: "Rebase {} onto",
        help: "upstream",
        available: idle,
        enabled: idle,
        command: Command::TerminalIf(opens_the_todo, &Command::Immediate(onto_upstream)),
    },
    TransientAction {
        key: "e",
        group: "Rebase {} onto",
        help: "elsewhere",
        available: idle,
        enabled: idle,
        command: Command::TerminalIf(
            opens_the_todo,
            &Command::Steps {
                steps: ELSEWHERE_STEPS,
                on_submit: submit_elsewhere,
            },
        ),
    },
    // `magit-rebase-interactive`: the todo is handed over as it is, so
    // the terminal goes with it - the same disposition `-i` gives the
    // three "Rebase onto" rows.
    TransientAction {
        key: "i",
        group: "Rebase",
        help: "interactively",
        available: idle,
        enabled: idle,
        command: Command::Dispatch(INTERACTIVELY),
    },
    TransientAction {
        key: "s",
        group: "Rebase",
        help: "a subset",
        available: idle,
        enabled: idle,
        command: Command::TerminalIf(
            opens_the_todo,
            &Command::Steps {
                steps: SUBSET_STEPS,
                on_submit: submit_subset,
            },
        ),
    },
    // `magit-rebase-edit-commit`: the todo says `edit`, so git stops with
    // the commit checked out and hands wagit back its own screen. No
    // editor anywhere in it, so an ordinary worker job.
    TransientAction {
        key: "m",
        group: "Rebase",
        help: "to modify a commit",
        available: idle,
        enabled: idle,
        command: Command::Dispatch(MODIFY),
    },
    // `magit-rebase-reword-commit`: the one rewriting row that still
    // opens an editor, because rewording *is* opening one.
    TransientAction {
        key: "w",
        group: "Rebase",
        help: "to reword a commit",
        available: idle,
        enabled: idle,
        command: Command::Dispatch(REWORD),
    },
    // `magit-rebase-remove-commit`, the one of the four passing `confirm`
    // non-nil: it takes the `magit-log-select` branch every time, even
    // with a commit at point.
    //
    // **Plain `Dispatch`, like all four** (#121, #122). The selection is a
    // buffer, which `dispatch::rebase` opens when no commit is to hand -
    // and `confirms()` there is what makes this row reach it even with one,
    // where `i`/`m`/`w` run straight away.
    TransientAction {
        key: "k",
        group: "Rebase",
        help: "to remove a commit",
        available: idle,
        enabled: idle,
        command: Command::Dispatch(REMOVE),
    },
    // The one interactive-rebase row wagit *can* run: an autosquash needs
    // no decisions, so accepting the generated todo list is the whole of
    // the editor step.
    TransientAction {
        key: "f",
        group: "Rebase",
        help: "to autosquash",
        available: idle,
        enabled: idle,
        command: Command::Steps {
            steps: AUTOSQUASH_STEPS,
            on_submit: submit_autosquash,
        },
    },
    TransientAction {
        key: "r",
        group: "Actions",
        help: "Continue",
        available: running,
        enabled: running,
        command: Command::Dispatch(CONTINUE),
    },
    TransientAction {
        key: "s",
        group: "Actions",
        help: "Skip",
        available: running,
        enabled: running,
        command: Command::Immediate(skip),
    },
    // `magit-rebase-edit`: `git rebase --edit-todo`, which reopens the todo
    // of the rebase already underway. Always an editor, so always through
    // the terminal - there is no argument that could make it otherwise.
    TransientAction {
        key: "e",
        group: "Actions",
        help: "Edit",
        available: running,
        enabled: running,
        command: Command::Terminal(&Command::Immediate(edit_todo)),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// **Every switch the popup offers reaches the command.** This is now
    /// the *only* chord-to-`RebaseOptions` mapping - `dispatch::rebase`'s
    /// own `Args` was a second copy until it was collapsed onto this - so
    /// a chord dropped here is dropped for every rebase row at once, and
    /// nothing else was proving any of them.
    ///
    /// Both directions per chord, which is what a single-direction test
    /// misses: `assert!(read(&one))` alone passes for a field wired to a
    /// constant `true`, and the complement is what catches that.
    #[test]
    fn each_chord_reaches_the_field_it_names() {
        type Field<'a> = (&'a str, fn(&RebaseOptions) -> bool);
        let field: &[Field] = &[
            ("-k", |o| o.keep_empty),
            ("-u", |o| o.update_refs),
            ("-d", |o| o.committer_date_is_author_date),
            ("-t", |o| o.ignore_date),
            ("-a", |o| o.autosquash),
            ("-A", |o| o.autostash),
            ("-h", |o| o.no_verify),
            ("-i", |o| o.interactive),
        ];
        let none = options_from(&Options::new(), "");

        for (chord, read) in field {
            let mut opts = Options::new();
            opts.enable(chord);
            assert!(
                read(&options_from(&opts, "")),
                "`{chord}` did not reach its field"
            );
            assert!(!read(&none), "`{chord}`'s field is set without it");
        }
    }

    /// `onto` is the caller's, not a switch: the four rewriting rows pass
    /// `""` because they say where to start through the commit instead.
    #[test]
    fn onto_is_carried_through_untouched() {
        assert_eq!(options_from(&Options::new(), "@{push}").onto, "@{push}");
    }

    /// `-r`'s two values reach the field, and neither is the other -
    /// unlike the boolean chords above, `-r` is a `ValueReader` whose
    /// answer is set with `Options::set`, not `enable`.
    #[test]
    fn rebase_merges_reaches_the_field_as_the_value_named() {
        use wagit_domain::service::RebaseMerges;

        let mut cousins = Options::new();
        cousins.set("-r", "rebase-cousins");
        assert_eq!(
            options_from(&cousins, "").rebase_merges,
            Some(RebaseMerges::RebaseCousins)
        );

        let mut no_cousins = Options::new();
        no_cousins.set("-r", "no-rebase-cousins");
        assert_eq!(
            options_from(&no_cousins, "").rebase_merges,
            Some(RebaseMerges::NoRebaseCousins)
        );

        assert_eq!(options_from(&Options::new(), "").rebase_merges, None);
    }
}
