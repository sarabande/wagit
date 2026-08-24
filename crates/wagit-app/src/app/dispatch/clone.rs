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
    let args = crate::clone_actions::args_from(t.options(), kind);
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
