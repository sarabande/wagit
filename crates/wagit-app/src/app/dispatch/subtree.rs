//! `O`'s two rows open the two prefixes below it, as magit's nested
//! transients do.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8) -> Result<(), GitError> {
    let next = match tag {
        crate::subtree_actions::OPEN_IMPORT => Modal::subtree_import(),
        crate::subtree_actions::OPEN_EXPORT => Modal::subtree_export(),
        _ => return super::unhandled("subtree", tag),
    };
    app.modal = Some(next);
    Ok(())
}
