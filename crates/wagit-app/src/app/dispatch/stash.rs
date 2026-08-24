//! The stash popup's Drop row - hands back rather than running: the index
//! it was opened on becomes a confirmation prompt.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8) -> Result<(), GitError> {
    if tag != crate::stash_actions::CONFIRM_DROP {
        return super::unhandled("stash", tag);
    }
    let Some(Modal::Stash(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    let Some(index) = t.ctx else {
        return Ok(());
    };
    app.modal = Some(Modal::confirm(
        format!("Drop stash@{{{index}}}? (y or n)"),
        crate::modal::PendingAction::DropStash { index },
    ));
    Ok(())
}
