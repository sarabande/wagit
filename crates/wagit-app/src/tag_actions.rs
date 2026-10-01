//! `magit-tag`, opened with `t`. Its layout, dumped at
//! `transient-default-level 4`:
//!
//! ```text
//! [Arguments]
//!   -f  Force            --force
//!   -e  Edit message     --edit
//!   -a  Annotate         --annotate
//!   -s  Sign             --sign
//!   -u  Sign as          --local-user=
//! [Create]      [Do]
//!   t  tag         k  delete
//!   r  release     p  prune
//! ```
//!
//! (`-u`'s key is its `:shortarg`, since `magit-tag:--local-user` sets no
//! `:key` - the layout dump prints that column blank, and the source is
//! where the answer is.)
//!
//! **All five switches are live.** `magit-tag-create` runs through
//! `magit-run-git-with-editor`, so `--annotate`/`--edit` open a message
//! editor and `--sign`/`--local-user=` may prompt gpg for a passphrase -
//! both need the terminal. `t`'s create-tag row gets there through
//! `Command::TerminalIf(asks_on_the_terminal, ...)`, the same terminal-
//! handoff shape the rebase popup's rewriting rows use: `-a`/`-e`/`-s`/`-u`
//! toggle normally, and pressing `t` hands the terminal over only when
//! `tag_options(...).needs_terminal()` says one of them will actually ask
//! for something.
//!
//! **Every action row runs.** `r` release and `p` prune were the last two
//! dimmed ones: `magit-tag-release` bumps a version string matched against
//! `magit-release-tag-regexp` (see `wagit_domain::tag`), and
//! `magit-tag-prune` diffs the local tag list against a remote's and then
//! offers each difference for deletion separately.

use crate::transient::{Command, Match, Options, Step, Switch, TransientAction};
use std::borrow::Cow;
use wagit_domain::GitError;
use wagit_domain::service::TagOptions;
use wagit_domain::service::prelude::*;

pub const SWITCHES: &[Switch] = &[
    Switch {
        key: "-f",
        label: "Force",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-e",
        label: "Edit message",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-a",
        label: "Annotate",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-s",
        label: "Sign",
        enabled: true,
        group: "Arguments",
    },
    Switch {
        key: "-u",
        label: "Sign as",
        enabled: true,
        group: "Arguments",
    },
];

/// `r`, `magit-tag-release`.
pub const RELEASE: u8 = 0;

/// What the tag popup resolves when it opens: the tag rows a region
/// covers, in row order (#132).
///
/// `(magit-region-values 'tag)` - **tags only**, so a region of branch
/// rows in the same buffer answers nothing and `t k`'s read opens as
/// usual. Empty when there is no region, which is magit's `if-let`'s
/// second arm.
#[derive(Clone, Default)]
pub struct Ctx {
    pub region: Vec<String>,
}

fn always(_ctx: &Ctx) -> bool {
    true
}

/// Whether the region has already answered the tag read - magit's
/// `if-let`, as a [`Step`] predicate.
fn region_answers(ctx: &Ctx) -> bool {
    !ctx.region.is_empty()
}

/// Magit completes the new tag's name over the *existing* tags
/// (`magit-completing-read "Create tag" (magit-list-tags)`), which reads
/// oddly until you want `v1.2.4` next to `v1.2.3`. The picker accepts typed
/// text that matches nothing, which is how a genuinely new name gets in.
fn existing_tags<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    service.list_tags().unwrap_or_default()
}

fn branch_or_commit<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    wagit_domain::branch::checkout_candidates(service)
}

const CREATE_STEPS: &[Step<dyn GitService, Ctx>] = &[
    Step {
        require_match: Match::Free,
        prompt: "Create tag (enter to confirm, esc to cancel):",
        items: Some(existing_tags),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::NonEmpty,
        prompt: "Place tag on (enter to confirm, esc to cancel):",
        items: Some(branch_or_commit),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

/// The prefill for `t r`'s prompt, recomputed here rather than carried:
/// `Step::initial` sees the service, and the plan is a function of the tag
/// list and `HEAD`'s subject, both of which it can read. Magit computes
/// its own DEF inside `interactive` at the same moment, for the same
/// reason.
fn release_prefill<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> String {
    match release_plan(service) {
        wagit_domain::tag::Plan::Ask { initial, .. } => initial,
        // Unreachable in practice: the prompt only opens for `Ask`. A tag
        // name is still the honest answer for the editor to hold.
        wagit_domain::tag::Plan::Ready { tag } => tag,
    }
}

/// `magit-tag-release`'s reads: every tag, and `HEAD`'s subject.
pub fn release_plan(service: &dyn GitService) -> wagit_domain::tag::Plan {
    let tags = service.list_tags().unwrap_or_default();
    let head_subject = service
        .recent_commits(1)
        .ok()
        .and_then(|commits| commits.into_iter().next())
        .map(|commit| commit.summary)
        .unwrap_or_default();
    wagit_domain::tag::release_plan(&tags, &head_subject)
}

/// The question `magit-tag-release` composed, which differs between its
/// two asking cases and can name the previous tag.
fn release_prompt(ctx: &crate::modal::PromptCtx, _answers: &[String]) -> Cow<'static, str> {
    match ctx {
        crate::modal::PromptCtx::TagRelease { prompt, .. } => {
            Cow::Owned(format!("{prompt} (enter to confirm, esc to cancel):"))
        }
        // Unreachable: `t r`'s asking branch is the only thing that opens
        // this table, and it always opens it on a `TagRelease`. Loud in a
        // debug build rather than quietly plausible wording.
        ctx => {
            debug_assert!(false, "RELEASE_STEPS opened on {ctx:?}");
            Cow::Borrowed("Create release tag (enter to confirm, esc to cancel):")
        }
    }
}

/// One step, worded from what the prompt was opened on - magit's two
/// asking cases differ in it, and one of them names the previous tag.
/// `prompt` below is therefore never rendered: `prompt_for` is always set
/// here, and it always answers.
pub const RELEASE_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] = &[Step {
    // `read-string`, which takes whatever is typed - it is naming a tag
    // that does not exist yet, so a candidate list would be beside the
    // point.
    require_match: Match::Free,
    prompt: "Create release tag (enter to confirm, esc to cancel):",
    items: None,
    initial: Some(release_prefill),
    prompt_for: Some(release_prompt),
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `p`, `magit-tag-prune`, which reads its remote first.
pub const PRUNE: u8 = 1;

fn remotes<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    service.list_remotes().unwrap_or_default()
}

/// `magit-read-remote "Prune tags using remote"`, whose REQUIRE-MATCH is
/// `t` - the default for `magit-read-remote`, and a remote git has not
/// got is nothing to compare against.
pub const PRUNE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Prune tags using remote (enter to confirm, esc to cancel):",
    items: Some(remotes),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `k`, `magit-tag-delete`, which asks the session for a confirmation
/// when a region has answered its read - so the row hands its answer back
/// rather than running.
pub const DELETE: u8 = 2;

pub const DELETE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Delete tag (enter to confirm, esc to cancel):",
    items: Some(existing_tags),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: Some(region_answers),
    choices: None,
}];

/// `magit-tag-arguments`, read off the popup.
fn tag_options<'a>(name: &'a str, rev: &'a str, opts: &'a Options) -> TagOptions<'a> {
    TagOptions {
        name,
        rev,
        force: opts.contains("-f"),
        edit: opts.contains("-e"),
        annotate: opts.contains("-a"),
        sign: opts.contains("-s"),
        local_user: opts.value("-u"),
    }
}

/// Whether this press will ask the user something on the terminal - a
/// message to type, or a passphrase for gpg.
fn asks_on_the_terminal(options: &Options) -> bool {
    tag_options("", "", options).needs_terminal()
}

fn submit_create(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [name, rev] = answers else {
        unreachable!("CREATE_STEPS asks for exactly two")
    };
    service.create_tag(&tag_options(name, rev, opts))
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "t",
        group: "Create",
        help: "tag",
        available: always,
        enabled: always,
        command: Command::TerminalIf(
            asks_on_the_terminal,
            &Command::Steps {
                steps: CREATE_STEPS,
                on_submit: submit_create,
            },
        ),
    },
    // `magit-tag-release`. Hands a tag back rather than running: two of
    // its three cases ask a question whose *wording* names the previous
    // tag, which a `Step` cannot compute, and the third asks nothing at
    // all - so which of the two happens is `App`'s to decide. See
    // `wagit_domain::tag::release_plan`.
    TransientAction {
        key: "r",
        group: "Create",
        help: "release",
        available: always,
        enabled: |_| true,
        command: Command::Dispatch(RELEASE),
    },
    // Deleting one tag needs no confirmation - `magit-tag-delete`'s own
    // `magit-confirm` is on its *region* branch alone, and its single
    // branch is a bare `magit-read-tag`. Which of the two applies is the
    // session's to decide, since only the region branch opens a
    // confirmation, so the row hands its answer back (#132).
    TransientAction {
        key: "k",
        group: "Do",
        help: "delete",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: DELETE,
            steps: DELETE_STEPS,
        },
    },
    // `magit-tag-prune`, which reads a remote and then asks up to two
    // questions about what it found there - so the row hands its answer
    // back rather than running.
    TransientAction {
        key: "p",
        group: "Do",
        help: "prune",
        available: always,
        enabled: |_| true,
        command: Command::DispatchSteps {
            tag: PRUNE,
            steps: PRUNE_STEPS,
        },
    },
];
