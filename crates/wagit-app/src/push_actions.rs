//! The 3 push-transient actions' `SWITCHES`/`ACTIONS` table and adapters
//! onto `wagit_domain::push`'s pure functions (Task 5).

use crate::transient::{Command, Match, Options, Step, TransientAction};
use std::borrow::Cow;
use wagit_domain::GitError;
use wagit_domain::push::{
    Switches, push, push_matching, push_refspecs, push_tag, push_tags, push_to, set_upstream,
    tag_candidates,
};
use wagit_domain::service::prelude::*;

pub fn switches_from(options: &Options) -> Switches {
    Switches {
        force_with_lease: options.contains("-f"),
        force: options.contains("-F"),
        no_verify: options.contains("-h"),
        dry_run: options.contains("-n"),
        tags: options.contains("-T"),
        follow_tags: options.contains("-t"),
    }
}

pub const SWITCHES: &[crate::transient::Switch] = &[
    crate::transient::Switch {
        key: "-f",
        label: "Force with lease (--force-with-lease)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-F",
        label: "Force (--force)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-h",
        label: "Disable hooks (--no-verify)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-n",
        label: "Dry run (--dry-run)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-T",
        label: "Include all tags (--tags)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-t",
        label: "Include related annotated tags (--follow-tags)",
        enabled: true,
        group: "Arguments",
    },
];

fn run_push(service: &dyn GitService, _ctx: &(), opts: &Options) -> Result<(), GitError> {
    push(service, switches_from(opts))
}

fn run_set_upstream(service: &dyn GitService, _ctx: &(), opts: &Options) -> Result<(), GitError> {
    set_upstream(service, switches_from(opts))
}

fn submit_push_to(
    service: &dyn GitService,
    _ctx: &(),
    opts: &Options,
    text: &str,
) -> Result<(), GitError> {
    push_to(service, text, switches_from(opts))
}

fn remotes(service: &dyn GitService) -> Vec<String> {
    service.list_remotes().unwrap_or_default()
}

fn submit_push_tags(
    service: &dyn GitService,
    _ctx: &(),
    opts: &Options,
    remote: &str,
) -> Result<(), GitError> {
    push_tags(service, remote, switches_from(opts))
}

/// `T`, magit's `magit-push-tag`: the tag first, then where to send it.
/// Both steps are pickers, and neither list depends on the other answer -
/// every remote can take any tag.
const TAG_STEPS: &[Step<dyn GitService, ()>] = &[
    Step {
        require_match: Match::Exact,
        prompt: "Push tag (enter to confirm, esc to cancel):",
        items: Some(tags_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::Exact,
        prompt: "Push it to remote (enter to confirm, esc to cancel):",
        items: Some(remotes_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

/// `m`, magit's `magit-push-matching`: one remote, then the bare `:`
/// refspec.
///
/// Magit reads the remote with `magit-read-remote`'s `use-only` flag set,
/// which skips the prompt entirely when the repository has exactly one
/// remote. wagit's picker always opens - a narrow, deliberate divergence:
/// `Step` has no "skip when the list has one entry" notion, and with one
/// candidate the picker is a single `RET`.
const MATCHING_STEPS: &[Step<dyn GitService, ()>] = &[Step {
    require_match: Match::Exact,
    prompt: "Push matching branches to",
    items: Some(remotes_step),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `r`, magit's `magit-push-refspecs`: a remote, then one typed line of
/// refspecs.
///
/// The second step is free text because its reader is
/// `magit-completing-read-multiple` - the same `crm-separator` rule `>`'s
/// directories and the diff popup's `--` already follow. Magit completes
/// the part before a colon over `HEAD` plus the local branch names, which
/// a single-select picker cannot offer alongside free text, so the
/// candidates are dropped rather than the multi-value read.
const REFSPEC_STEPS: &[Step<dyn GitService, ()>] = &[
    Step {
        require_match: Match::Exact,
        prompt: "Push to remote",
        items: Some(remotes_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::NonEmpty,
        prompt: "Push refspec,s (separated by commas)",
        items: None,
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

/// `o` `magit-push-other`: a local branch or commit, then where to send
/// it. The target step is prefilled with magit's own computed default and
/// filters the remote-tracking branches by what is typed - `Step` carrying
/// `initial` *and* `items` is a faithful analogue of
/// `magit-completing-read`'s DEFAULT beside its candidate list.
const PUSH_OTHER_STEPS: &[Step<dyn GitService, ()>] = &[
    Step {
        require_match: Match::NonEmpty,
        prompt: "Push",
        items: Some(local_branches_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::NonEmpty,
        // `magit-push-other` words this `(format "Push %s to" source)`
        // (magit-push.el:194) - the source being the answer to the step
        // above, which is why the wording is computed rather than fixed.
        // `prompt` is never rendered here; `prompt_for` always answers.
        prompt: "Push it to",
        items: Some(remote_branches_step),
        initial: Some(push_other_default_step),
        prompt_for: Some(push_other_target_prompt),
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

/// `(format "Push %s to" source)`. The fallback wording is unreachable -
/// this is the second step, so the first has been answered - but a step
/// cannot say that in its type.
fn push_other_target_prompt<C>(_ctx: &C, answers: &[String]) -> Cow<'static, str> {
    match answers.first() {
        Some(source) => Cow::Owned(format!("Push {source} to")),
        None => Cow::Borrowed("Push it to"),
    }
}

fn local_branches_step<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    wagit_domain::branch::local_branch_candidates(service)
}

fn remote_branches_step<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> Vec<String> {
    let source = answers.first().map(String::as_str).unwrap_or_default();
    wagit_domain::push::remote_branch_candidates(service, source)
}

fn push_other_default_step<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> String {
    answers
        .first()
        .and_then(|source| wagit_domain::push::push_other_default(service, source))
        .unwrap_or_default()
}

fn submit_push_other(
    service: &dyn GitService,
    _ctx: &(),
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [source, target] = answers else {
        unreachable!("PUSH_OTHER_STEPS asks for exactly two")
    };
    if source.is_empty() || target.is_empty() {
        return Ok(());
    }
    wagit_domain::push::push_other(service, source, target, switches_from(opts))
}

fn submit_matching(
    service: &dyn GitService,
    _ctx: &(),
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let Some(remote) = answers.first().filter(|r| !r.is_empty()) else {
        return Ok(());
    };
    push_matching(service, remote, switches_from(opts))
}

fn submit_refspecs(
    service: &dyn GitService,
    _ctx: &(),
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [remote, refspecs] = answers else {
        unreachable!("REFSPEC_STEPS asks for exactly two")
    };
    let refspecs = wagit_domain::crm::split(refspecs);
    if remote.is_empty() || refspecs.is_empty() {
        return Ok(());
    }
    push_refspecs(service, remote, &refspecs, switches_from(opts))
}

fn tags_step<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    tag_candidates(service)
}

fn remotes_step<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    remotes(service)
}

fn submit_push_tag(
    service: &dyn GitService,
    _ctx: &(),
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [tag, remote] = answers else {
        unreachable!("TAG_STEPS asks for exactly two")
    };
    push_tag(service, tag, remote, switches_from(opts))
}

/// `C`: opens `magit-branch-configure` on the checked-out branch.
pub const OPEN_BRANCH_CONFIGURE: u8 = 0;

pub const ACTIONS: &[TransientAction<dyn GitService, (), GitError>] = &[
    TransientAction {
        key: "p",
        group: "Push {} to",
        help: "pushRemote, setting that",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_push),
    },
    TransientAction {
        key: "u",
        group: "Push {} to",
        help: "Set upstream & push",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_set_upstream),
    },
    TransientAction {
        key: "e",
        group: "Push {} to",
        help: "Push elsewhere",
        available: |_| true,
        enabled: |_| true,
        command: Command::NeedsInput {
            prompt: "Remote/refspec, e.g. \"origin my-branch\" (enter to confirm, esc to cancel):",
            initial: crate::transient::no_prefill,
            on_submit: submit_push_to,
        },
    },
    TransientAction {
        key: "o",
        group: "Push",
        help: "another branch",
        available: |_| true,
        enabled: |_| true,
        command: Command::Steps {
            steps: PUSH_OTHER_STEPS,
            on_submit: submit_push_other,
        },
    },
    TransientAction {
        key: "r",
        group: "Push",
        help: "explicit refspecs",
        available: |_| true,
        enabled: |_| true,
        command: Command::Steps {
            steps: REFSPEC_STEPS,
            on_submit: submit_refspecs,
        },
    },
    TransientAction {
        key: "m",
        group: "Push",
        help: "matching branches",
        available: |_| true,
        enabled: |_| true,
        command: Command::Steps {
            steps: MATCHING_STEPS,
            on_submit: submit_matching,
        },
    },
    // `T` needs a tag *and* a remote - two prompts, where a transient row
    // once got one. `Command::Steps` closed that gap and this row runs;
    // the comment claimed it "stays listed and dimmed" long after.
    // `-T`/`-t` cover pushing tags along with a branch, the common want.
    TransientAction {
        key: "T",
        group: "Push",
        help: "a tag",
        available: |_| true,
        enabled: |_| true,
        command: Command::Steps {
            steps: TAG_STEPS,
            on_submit: submit_push_tag,
        },
    },
    TransientAction {
        key: "t",
        group: "Push",
        help: "all tags",
        available: |_| true,
        enabled: |_| true,
        command: Command::NeedsSelection {
            prompt: "Push all tags to remote (enter to confirm, esc to cancel):",
            items: remotes,
            require_match: Match::Exact,
            on_submit: submit_push_tags,
        },
    },
    // `magit-branch-configure` reached from a non-`magit-branch` prefix.
    // Its `interactive` spec reuses the ambient branch only when
    // `transient-current-command` is *not* `magit-branch`; here it is
    // `magit-push`, so the clause is true and it goes straight to the
    // checked-out branch with **no picker** - the same asymmetry `f C`
    // and `F C` already implement, and the opposite of `b`'s own `C`.
    TransientAction {
        key: "C",
        group: "Configure",
        help: "Set variables...",
        available: |_| true,
        enabled: |_| true,
        command: Command::Dispatch(OPEN_BRANCH_CONFIGURE),
    },
];
