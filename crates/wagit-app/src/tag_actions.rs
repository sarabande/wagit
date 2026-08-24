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
//! **Four of the five switches are dimmed, and three of them for the same
//! reason `GIT_EDITOR=true` exists.** `magit-tag-create` runs through
//! `magit-run-git-with-editor`, so `--annotate` and `--edit` both hand the
//! terminal to an editor wagit owns and cannot give away. `--sign` and
//! `--local-user=` want a gpg passphrase prompt on that same terminal.
//! Turning `-a` into a "type the message here" step would be wagit's own
//! flow wearing magit's key, which is exactly what the standing rule
//! forbids - so they stay listed, in place, inert.
//!
//! `r` release and `p` prune are dimmed for want of machinery rather than a
//! terminal: `magit-tag-release` bumps a version string matched against
//! `magit-release-tag-regexp`, and `magit-tag-prune` diffs the local tag
//! list against a remote's before offering a multi-selection.

use crate::transient::{Command, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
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
        enabled: false,
        group: "Arguments",
    },
    Switch {
        key: "-a",
        label: "Annotate",
        enabled: false,
        group: "Arguments",
    },
    Switch {
        key: "-s",
        label: "Sign",
        enabled: false,
        group: "Arguments",
    },
    Switch {
        key: "-u",
        label: "Sign as",
        enabled: false,
        group: "Arguments",
    },
];

pub type Ctx = ();

fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
}

/// Magit completes the new tag's name over the *existing* tags
/// (`magit-completing-read "Create tag" (magit-list-tags)`), which reads
/// oddly until you want `v1.2.4` next to `v1.2.3`. The picker accepts typed
/// text that matches nothing, which is how a genuinely new name gets in.
fn existing_tags(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    service.list_tags().unwrap_or_default()
}

fn branch_or_commit(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    wagit_domain::branch::checkout_candidates(service)
}

const CREATE_STEPS: &[Step<dyn GitService>] = &[
    Step {
        prompt: "Create tag (enter to confirm, esc to cancel):",
        items: Some(existing_tags),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
    Step {
        prompt: "Place tag on (enter to confirm, esc to cancel):",
        items: Some(branch_or_commit),
        initial: None,
        prompt_for: None,
        answered_by: None,
        choices: None,
    },
];

const DELETE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Delete tag (enter to confirm, esc to cancel):",
    items: Some(existing_tags),
    initial: None,
    prompt_for: None,
    answered_by: None,
    choices: None,
}];

fn submit_create(
    service: &dyn GitService,
    _ctx: &Ctx,
    opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [name, rev] = answers else {
        unreachable!("CREATE_STEPS asks for exactly two")
    };
    service.create_tag(name, rev, opts.contains("-f"))
}

fn submit_delete(
    service: &dyn GitService,
    _ctx: &Ctx,
    _opts: &Options,
    answers: &[String],
) -> Result<(), GitError> {
    let [name] = answers else {
        unreachable!("DELETE_STEPS asks for exactly one")
    };
    service.delete_tag(name)
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "t",
        group: "Create",
        help: "tag",
        available: always,
        enabled: always,
        command: Command::Steps {
            steps: CREATE_STEPS,
            on_submit: submit_create,
        },
    },
    TransientAction {
        key: "r",
        group: "Create",
        help: "release",
        available: always,
        enabled: never,
        command: Command::Dispatch(255),
    },
    // Deleting a tag needs no confirmation: magit's own `magit-tag-delete`
    // prompts only when a *region* marks several, and wagit has no region -
    // one tag at a time goes straight through, as it does there.
    TransientAction {
        key: "k",
        group: "Do",
        help: "delete",
        available: always,
        enabled: always,
        command: Command::Steps {
            steps: DELETE_STEPS,
            on_submit: submit_delete,
        },
    },
    TransientAction {
        key: "p",
        group: "Do",
        help: "prune",
        available: always,
        enabled: never,
        command: Command::Dispatch(255),
    },
];
