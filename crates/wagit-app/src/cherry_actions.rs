//! `Y`, magit's `magit-cherry`, and the step lists the other non-transient
//! commands read their arguments with.
//!
//! `magit-cherry` is a plain `defun`, like `magit-init`: it reads two
//! branches and opens `magit-cherry-mode`. So these are bare `Prompt`
//! steps rather than a popup's rows - magit shows no transient here, and
//! drawing one would be a widget it does not have.

use crate::transient::Step;
use wagit_domain::service::prelude::*;

/// A branch's configured upstream, short - magit's
/// `magit-get-upstream-branch`, which it offers as the default answer to
/// the cherry buffer's second question.
///
/// Built from `branch.<name>.remote`/`.merge` rather than from the
/// tracking ref, exactly as `show_refs::upstream_of` builds it: the
/// configuration is what magit reads.
fn upstream_of(service: &dyn GitService, branch: &str) -> Option<String> {
    let remote = service.config_string(&format!("branch.{branch}.remote"))?;
    let merge = service.config_string(&format!("branch.{branch}.merge"))?;
    let short = merge.strip_prefix("refs/heads/").unwrap_or(&merge);
    Some(if remote == "." {
        short.to_string()
    } else {
        format!("{remote}/{short}")
    })
}

/// `magit-patch-save`'s single question - `read-file-name "Write patch
/// file: "`, which wagit's line editor answers as it answers every other
/// path prompt.
pub const PATCH_FILE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Write patch file",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: None,
    initial: None,
}];

/// `magit-init`'s single question.
pub const INIT_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Create repository in",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: None,
    initial: None,
}];

/// `magit-file-rename`'s destination question - free text, matching how
/// `read-file-name` degrades everywhere else in wagit. The source file
/// itself needs no step at all: it is resolved from point before this
/// prompt even opens (`App::open_rename_prompt`), the same directness `K`
/// already has, and `prompt` here is only ever a fallback - the real
/// wording (which names that file) is supplied as a `prompt_override` at
/// open time, since a bare `Step` has no way to see it.
pub const RENAME_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Move to destination (enter to confirm, esc to cancel):",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: None,
    initial: None,
}];

/// `magit-cherry`'s two: `magit-read-branch "Cherry head"`, then
/// `magit-read-other-branch "Cherry upstream" head (magit-get-upstream-branch head)`.
///
/// The second excludes the first, which is what `magit-read-other-branch`'s
/// `exclude` argument does - comparing a branch with itself lists nothing.
/// Magit also *defaults* it to the head's upstream; wagit prefills the
/// editor with that instead, which is the same offer through the widget
/// wagit has.
pub const CHERRY_STEPS: &[Step<dyn GitService>] = &[
    Step {
        prompt: "Cherry head",
        prompt_for: None,
        answered_by: None,
        choices: None,
        items: Some(|service, _answers| wagit_domain::branch::checkout_candidates(service)),
        initial: None,
    },
    Step {
        prompt: "Cherry upstream",
        prompt_for: None,
        answered_by: None,
        choices: None,
        items: Some(|service, answers| {
            let head = answers.first().cloned().unwrap_or_default();
            wagit_domain::branch::checkout_candidates(service)
                .into_iter()
                .filter(|name| *name != head)
                .collect()
        }),
        initial: Some(|service, answers| {
            let head = answers.first().cloned().unwrap_or_default();
            upstream_of(service, &head).unwrap_or_default()
        }),
    },
];
