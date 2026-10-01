//! `C`, `magit-clone`. Every row hands a tag back: a clone ends by
//! re-pointing the session, which is not a worker's job.

use super::App;
use crate::app::Status;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    let Some(Modal::Clone(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    let Some(kind) = crate::clone_actions::kind_for(tag) else {
        app.modal = None;
        return super::unhandled("clone", tag);
    };
    let args = crate::clone_actions::args_from(t.options(), kind.clone());
    let prefixed = t.steps_prefix();
    app.modal = None;
    let Some(repository) =
        crate::clone_actions::repository_from(|key| app.service.config_string(key), &answers)
            .filter(|r| !r.is_empty())
    else {
        // Magit's own `user-error` for a shorthand that names no owner and
        // no configured one.
        app.status = Status::Error(
            "Set the host's user variable or specify the owner explicitly".to_string(),
        );
        return Ok(());
    };
    let Some(directory) = answers.get(2).filter(|d| !d.is_empty()).cloned() else {
        return Ok(());
    };
    // `magit-clone-shallow`'s fourth read, asked **only** under a prefix
    // argument (magit-clone.el:185) and asked *last*, where
    // `magit-clone-read-args` leaves off. The flag is the one the step
    // sequence was opened under rather than this keypress's - magit reads
    // all of this inside one command invocation, so `current-prefix-arg`
    // is live throughout; wagit's steps span keypresses, which is what
    // `Transient::steps_prefix` exists for.
    if prefixed && matches!(kind, wagit_domain::types::CloneKind::Shallow { .. }) {
        app.modal = Some(Modal::prompt(
            app.service.as_ref(),
            crate::clone_actions::DEPTH_STEPS,
            crate::dispatch_actions::CLONE_DEPTH,
            crate::modal::PromptCtx::CloneDepth {
                repository,
                directory,
                args,
            },
        ));
        return Ok(());
    }
    run(app, repository, directory, args)
}

/// The clone itself, shared by the ordinary route and the one that had to
/// stop and read a depth first.
pub(super) fn run(
    app: &mut App,
    repository: String,
    directory: String,
    args: wagit_domain::types::CloneArgs,
) -> Result<(), GitError> {
    // **The kind is read back out of `args`**, which is where the depth
    // lives - a separate `kind` parameter was silently ignored by the
    // argv, since `CloneArgs::kind` is what `commands::clone` reads.
    let kind = args.kind.clone();
    app.service.clone(&repository, &directory, &args)?;
    // A bare or mirror clone has no worktree, and `Repository::open`
    // refuses one - so magit's "then show the status buffer" half has
    // nowhere to go. The clone still happened, and the status row says
    // where.
    if kind.has_worktree() {
        app.pending_reopen = Some(std::path::PathBuf::from(directory));
    } else {
        app.status = Status::Message(format!("Cloned to {directory}"));
    }
    Ok(())
}
