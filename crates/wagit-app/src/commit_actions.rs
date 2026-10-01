//! The commit-transient's `SWITCHES`/`ACTIONS` table and adapters onto the
//! 11 pure functions in `wagit_domain::commit` - the popup-wiring half that
//! the pure functions live in `wagit-domain` so they can be tested
//! without any popup machinery, and the table that binds keys to them
//! lives here.

use crate::transient::{Command, Match, Options, Step, TransientAction, ValueReader};
use wagit_domain::GitError;
use wagit_domain::commit::{
    Switches, alter, amend, augment, commit, extend, fixup, instant_fixup, instant_squash, revise,
    reword, squash,
};
use wagit_domain::service::prelude::*;

pub fn switches_from(options: &Options) -> Switches<'_> {
    Switches {
        all: options.contains("-a"),
        allow_empty: options.contains("-e"),
        no_verify: options.contains("-n"),
        reset_author: options.contains("-R"),
        author: options.value("-A"),
        reuse_message: options.value("-C"),
    }
}

/// The two switches that read a value instead of toggling - magit's
/// `magit:--author` and `magit-commit:--reuse-message`, both
/// `transient-option`s.
pub const VALUE_OPTIONS: &[&str] = &["-A", "-C"];

/// ...and both read it with a `magit-completing-read` rather than a bare
/// `read-string`, so both offer candidates.
pub const VALUE_READERS: &[ValueReader<dyn GitService>] = &[
    ValueReader {
        chord: "-A",
        items: authors,
        default: None,
        require_match: false,
        always_read: false,
    },
    ValueReader {
        chord: "-C",
        items: refnames,
        default: Some(orig_head),
        // `magit-read-reuse-message` passes REQUIRE-MATCH nil, so a
        // revision the refname list does not hold is still typeable.
        require_match: false,
        always_read: false,
    },
];

/// `magit-transient-read-person`'s candidates.
fn authors(service: &dyn GitService) -> Vec<String> {
    service.commit_authors().unwrap_or_default()
}

/// `magit-read-reuse-message`'s candidates: `magit-list-refnames`, called
/// with INCLUDE-SPECIAL nil.
fn refnames(service: &dyn GitService) -> Vec<String> {
    service.list_refnames().unwrap_or_default()
}

/// ...and its DEFAULT, which is `ORIG_HEAD` only when that ref resolves -
/// so it is offered exactly when reusing it is possible, and is not among
/// the candidates above.
fn orig_head(service: &dyn GitService) -> String {
    if service.rev_verify("ORIG_HEAD") {
        "ORIG_HEAD".to_string()
    } else {
        String::new()
    }
}

pub const SWITCHES: &[crate::transient::Switch] = &[
    crate::transient::Switch {
        key: "-a",
        label: "Stage all modified and deleted files (--all)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-e",
        label: "Allow empty commit (--allow-empty)",
        enabled: true,
        group: "Arguments",
    },
    // **`-v` is permanent, and not for the editor-wall reason.** git's
    // `--verbose` puts the staged diff, commented out, into the *message
    // buffer* so you can read it while writing - and wagit never opens
    // one: every commit row hands git the message on stdin (`-F -`, see
    // `commands::commit`), which skips the editor entirely. There is
    // nothing for the switch to decorate, so enabling it would show an
    // argument that changes nothing. Magit's own rows do open an editor,
    // through `with-editor`; reading the message in wagit's own widget
    // instead is the deliberate divergence this switch is downstream of.
    crate::transient::Switch {
        key: "-v",
        label: "Show diff of changes to be committed (--verbose)",
        enabled: false,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-n",
        label: "Disable hooks (--no-verify)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-R",
        label: "Claim authorship and reset author date (--reset-author)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-A",
        label: "Override the author (--author)",
        enabled: true,
        group: "Arguments",
    },
    crate::transient::Switch {
        key: "-C",
        label: "Reuse commit message (--reuse-message)",
        enabled: true,
        group: "Arguments",
    },
];

/// Magit's Amend and Reword present HEAD's existing message for editing
/// rather than a blank field, so the common gesture - adjust the wording,
/// or accept it unchanged - is one keystroke. An empty field made "keep the
/// message" impossible to express, and submitting it made git abort.
fn head_message(service: &dyn GitService, _ctx: &Option<String>) -> String {
    service
        .recent_commits(1)
        .ok()
        .and_then(|c| c.into_iter().next())
        .map(|c| c.summary)
        .unwrap_or_default()
}

const MESSAGE_PROMPT: &str = "Commit message (enter to confirm, esc to cancel):";

fn head_message_step<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> String {
    head_message(service, &None)
}

/// The message step for every row that *replaces* HEAD's message, prefilled
/// with it as magit's editor is.
///
/// `answered_by: Some("-C")` for the same reason `MESSAGE_STEPS` has it:
/// `--reuse-message=` brings a message, git refuses one of ours beside it,
/// and magit's editor merely opens *holding* what `-C` supplies. Skipping
/// the prompt and letting `-C` carry the message is that outcome. Without
/// it these rows opened an editor, took what was typed, and then threw it
/// away inside `message_beside` - the switch showing as on and the typed
/// message silently lost, which is issue #36's own class.
const PREFILLED_MESSAGE_STEPS: &[Step<dyn GitService, Option<String>>] = &[Step {
    require_match: Match::Free,
    prompt: MESSAGE_PROMPT,
    items: None,
    initial: Some(head_message_step),
    prompt_for: None,
    answered_by: Some("-C"),
    answered_by_ctx: None,
    choices: None,
}];

/// The same, with no prefill - the rows that author a *new* message rather
/// than editing HEAD's.
const NEW_MESSAGE_STEPS: &[Step<dyn GitService, Option<String>>] = &[Step {
    require_match: Match::Free,
    prompt: MESSAGE_PROMPT,
    items: None,
    initial: None,
    prompt_for: None,
    answered_by: Some("-C"),
    answered_by_ctx: None,
    choices: None,
}];

fn run_fixup(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
) -> Result<(), GitError> {
    fixup(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts),
    )
}

fn run_squash(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
) -> Result<(), GitError> {
    squash(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts),
    )
}

fn run_instant_fixup(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
) -> Result<(), GitError> {
    instant_fixup(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts),
    )
}

/// The Create row's one question, which `-C` answers outright: with
/// `--reuse-message=` set there is no message left to ask for, git
/// refusing one alongside it. `Step::answered_by` is magit's
/// `magit-subtree-prefix` shape - a switch that *replaces* a prompt rather
/// than seeding it - and the answer it records is the ref itself, which
/// `submit_commit` then ignores in favour of the option it came from.
const MESSAGE_STEPS: &[Step<dyn GitService, Option<String>>] = &[Step {
    require_match: Match::Free,
    prompt: MESSAGE_PROMPT,
    items: None,
    initial: None,
    prompt_for: None,
    answered_by: Some("-C"),
    answered_by_ctx: None,
    choices: None,
}];

fn submit_commit(
    service: &dyn GitService,
    _target: &Option<String>,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [text] = answers else {
        unreachable!("MESSAGE_STEPS asks for exactly one")
    };
    commit(service, switches_from(opts), text)
}

fn submit_amend(
    service: &dyn GitService,
    _target: &Option<String>,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [text] = answers else {
        unreachable!("one message step")
    };
    amend(service, switches_from(opts), text)
}

fn submit_reword(
    service: &dyn GitService,
    _target: &Option<String>,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [text] = answers else {
        unreachable!("one message step")
    };
    reword(service, switches_from(opts), text)
}

fn submit_alter(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [text] = answers else {
        unreachable!("one message step")
    };
    alter(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts),
        text,
    )
}

fn submit_augment(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [text] = answers else {
        unreachable!("one message step")
    };
    augment(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts),
        text,
    )
}

fn submit_revise(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [text] = answers else {
        unreachable!("one message step")
    };
    revise(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts),
        text,
    )
}

fn submit_instant_squash(
    service: &dyn GitService,
    target: &Option<String>,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [text] = answers else {
        unreachable!("one message step")
    };
    instant_squash(
        service,
        target.as_deref().expect("available() guarantees Some"),
        switches_from(opts),
        text,
    )
}

fn has_target(target: &Option<String>) -> bool {
    target.is_some()
}
fn always(_target: &Option<String>) -> bool {
    true
}

pub const ACTIONS: &[TransientAction<dyn GitService, Option<String>, GitError>] = &[
    TransientAction {
        key: "c",
        group: "Create",
        help: "Commit",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: MESSAGE_STEPS,
            on_submit: submit_commit,
        },
    },
    TransientAction {
        key: "e",
        group: "Edit HEAD",
        help: "Extend",
        available: always,
        enabled: |_| true,
        command: Command::Immediate(run_extend),
    },
    TransientAction {
        key: "a",
        group: "Edit HEAD",
        help: "Amend",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: PREFILLED_MESSAGE_STEPS,
            on_submit: submit_amend,
        },
    },
    TransientAction {
        key: "w",
        group: "Edit HEAD",
        help: "Reword",
        available: always,
        enabled: |_| true,
        command: Command::Steps {
            steps: PREFILLED_MESSAGE_STEPS,
            on_submit: submit_reword,
        },
    },
    TransientAction {
        key: "f",
        group: "Edit",
        help: "Fixup",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_fixup),
    },
    TransientAction {
        key: "s",
        group: "Edit",
        help: "Squash",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_squash),
    },
    TransientAction {
        key: "A",
        group: "Edit",
        help: "Alter",
        available: has_target,
        enabled: |_| true,
        command: Command::Steps {
            steps: NEW_MESSAGE_STEPS,
            on_submit: submit_alter,
        },
    },
    TransientAction {
        key: "n",
        group: "Edit",
        help: "Augment",
        available: has_target,
        enabled: |_| true,
        command: Command::Steps {
            steps: NEW_MESSAGE_STEPS,
            on_submit: submit_augment,
        },
    },
    TransientAction {
        key: "W",
        group: "Edit",
        help: "Revise",
        available: has_target,
        enabled: |_| true,
        command: Command::Steps {
            steps: NEW_MESSAGE_STEPS,
            on_submit: submit_revise,
        },
    },
    TransientAction {
        key: "F",
        group: "Edit and rebase",
        help: "Instant fixup",
        available: has_target,
        enabled: |_| true,
        command: Command::Immediate(run_instant_fixup),
    },
    TransientAction {
        key: "S",
        group: "Edit and rebase",
        help: "Instant squash",
        available: has_target,
        enabled: |_| true,
        command: Command::Steps {
            steps: NEW_MESSAGE_STEPS,
            on_submit: submit_instant_squash,
        },
    },
];

fn run_extend(
    service: &dyn GitService,
    _target: &Option<String>,
    opts: &Options,
) -> Result<(), GitError> {
    extend(service, switches_from(opts))
}
