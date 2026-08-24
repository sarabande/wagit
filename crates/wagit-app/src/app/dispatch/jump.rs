//! `j`, `magit-status-jump` - every row moves the cursor and touches no
//! git, so like the diff popup's rows these hand a tag back rather than
//! becoming a job. `enabled` already refused any row whose section is
//! absent, so the lookup can only miss if the buffer changed under an open
//! popup, which nothing can do.

use super::App;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8) -> Result<(), GitError> {
    app.modal = None;
    match crate::jump_actions::section_for(tag) {
        Some(kind) => {
            app.outline.jump_to_section(kind);
            Ok(())
        }
        None => super::unhandled("jump", tag),
    }
}
