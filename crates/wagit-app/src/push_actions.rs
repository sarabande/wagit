//! The 3 push-transient actions' `SWITCHES`/`ACTIONS` table and adapters
//! onto `wagit_domain::push`'s pure functions (Task 5).

use crate::transient::{Command, Options, Step, TransientAction};
use wagit_domain::GitError;
use wagit_domain::push::{
    Switches, push, push_tag, push_tags, push_to, set_upstream, tag_candidates,
};
use wagit_domain::service::prelude::*;

pub fn switches_from(options: &Options) -> Switches {
    Switches {
        force_with_lease: options.contains("-f"),
        no_verify: options.contains("-h"),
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
        enabled: false,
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
        enabled: false,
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
const TAG_STEPS: &[Step<dyn GitService>] = &[
    Step {
        prompt: "Push tag (enter to confirm, esc to cancel):",
        items: Some(tags_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
    Step {
        prompt: "Push it to remote (enter to confirm, esc to cancel):",
        items: Some(remotes_step),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
];

fn tags_step(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    tag_candidates(service)
}

fn remotes_step(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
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

fn never(_ctx: &()) -> bool {
    false
}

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
        enabled: never,
        command: Command::Immediate(run_push),
    },
    TransientAction {
        key: "r",
        group: "Push",
        help: "explicit refspecs",
        available: |_| true,
        enabled: never,
        command: Command::Immediate(run_push),
    },
    TransientAction {
        key: "m",
        group: "Push",
        help: "matching branches",
        available: |_| true,
        enabled: never,
        command: Command::Immediate(run_push),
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
            on_submit: submit_push_tags,
        },
    },
    TransientAction {
        key: "C",
        group: "Configure",
        help: "Set variables...",
        available: |_| true,
        enabled: never,
        command: Command::Immediate(run_push),
    },
];
