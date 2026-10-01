//! `W`, `magit-patch`, and `w`, `magit-am` - two of `W`'s three rows open
//! `Am`/`PatchApply`, and `w`'s own `a` row opens `PatchApply` too.

use super::App;
use crate::app::Status;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch_patch(app: &mut App, tag: u8) -> Result<(), GitError> {
    use crate::patch_actions::{OPEN_AM, OPEN_APPLY, OPEN_CREATE, SAVE};
    match tag {
        OPEN_CREATE => {
            // `(magit-region-values 'commit t)`, read where the popup is
            // built rather than inside it: `patch_actions` is deliberately
            // `App`-agnostic, so the session resolves its scope.
            let region = app.context().region_commits();
            app.open_sub_transient(Modal::patch_create(region));
        }
        OPEN_AM => app.open_sub_transient(Modal::am(app.service.am_in_progress())),
        OPEN_APPLY => app.open_sub_transient(Modal::patch_apply()),
        SAVE => {
            app.modal = Some(Modal::prompt(
                app.service.as_ref(),
                crate::cherry_actions::PATCH_FILE_STEPS,
                crate::dispatch_actions::SAVE_PATCH,
                crate::modal::PromptCtx::None,
            ));
        }
        // Unreachable in practice - `Patch`'s own table has exactly these
        // four rows - but this is Rust's own exhaustiveness padding over
        // `u8`, not a deliberate default, so it closes the popup rather
        // than doing nothing, matching the original.
        _ => app.modal = None,
    }
    Ok(())
}

pub(super) fn dispatch_am(app: &mut App, tag: u8) -> Result<(), GitError> {
    // `w a` opens `magit-patch-apply`, a prefix of its own.
    if tag == crate::am_actions::OPEN_APPLY {
        app.open_sub_transient(Modal::patch_apply());
        return Ok(());
    }
    // Magit refuses to continue over unstaged changes, with its own
    // wording - a check, so the session makes it rather than a worker.
    if tag == crate::am_actions::CONTINUE {
        app.modal = None;
        if app.service.anything_unstaged()? {
            app.status = Status::Error("Cannot continue due to unstaged changes".to_string());
            return Ok(());
        }
        app.service.am_step("--continue")?;
        return Ok(());
    }
    super::unhandled("am", tag)
}
