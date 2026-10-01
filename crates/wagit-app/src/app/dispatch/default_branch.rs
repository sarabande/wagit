//! `magit-update-default-branch`, reached from two rows: the remote
//! popup's `d u` and the branch popup's `B`. One command, one handler.
//!
//! The read half runs inline, as magit's does: `git fetch --prune` and
//! `git remote set-head --auto` are network calls, but their answer is
//! what the rest of the command branches on, and wagit already runs
//! `git ls-remote` inline when a refspec picker opens. The *write* half
//! is local and sits behind the confirmation, where every other confirmed
//! action already is.

use super::App;
use crate::modal::{Modal, PendingAction};
use wagit_domain::GitError;
use wagit_domain::default_branch;

/// Runs the read, then asks whichever of magit's two questions applies.
pub(super) fn dispatch(app: &mut App) -> Result<(), GitError> {
    app.modal = None;
    let service = app.service.as_ref();

    let Some(remote) = default_branch::primary_remote(service) else {
        return Err(GitError::Refused(
            "Cannot determine primary remote".to_string(),
        ));
    };
    // Read the old name *before* the update, which is what rewrites it.
    let oldname = default_branch::current(service, &remote);
    let newname = default_branch::refresh(service, &remote)?;

    match oldname {
        // Unchanged on the remote. Magit still offers to repoint
        // upstreams, because a *local* branch may have been renamed
        // without its trackers following - so the question it asks is
        // which name to replace, not whether to proceed.
        Some(old) if old == newname => {
            app.modal = Some(Modal::prompt(
                app.service.as_ref(),
                crate::branch_actions::REPLACE_UPSTREAM_STEPS,
                crate::dispatch_actions::REPLACE_DEFAULT_UPSTREAM,
                crate::modal::PromptCtx::DefaultBranch { remote, newname },
            ));
            Ok(())
        }
        Some(old) => {
            confirm(app, remote, newname, old);
            Ok(())
        }
        // No local record of the old name at all, so magit asks which
        // branch is the one to be renamed.
        None => {
            app.modal = Some(Modal::prompt(
                app.service.as_ref(),
                crate::branch_actions::OLD_DEFAULT_STEPS,
                crate::dispatch_actions::NAME_OLD_DEFAULT,
                crate::modal::PromptCtx::DefaultBranch { remote, newname },
            ));
            Ok(())
        }
    }
}

/// Magit's own `y-or-n-p`, wording and doubled space included.
pub(super) fn confirm(app: &mut App, remote: String, newname: String, oldname: String) {
    app.modal = Some(Modal::confirm(
        format!(
            "Default branch changed from `{oldname}' to `{newname}' on {remote}.  \
             Do the same locally? (y or n)"
        ),
        PendingAction::UpdateDefaultBranch {
            remote,
            newname,
            oldname,
        },
    ));
}
