//! `j`, `magit-status-jump` - every row moves the cursor and touches no
//! git, so like the diff popup's rows these hand a tag back rather than
//! becoming a job. `enabled` already refused any row whose section is
//! absent, so the lookup can only miss if the buffer changed under an open
//! popup, which nothing can do.

use super::App;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8) -> Result<(), GitError> {
    // Read before the modal is dropped, though nothing here clears it -
    // the flag belongs to this keypress either way, and reading it at the
    // top keeps the two halves of the row (move, then maybe expand) next
    // to the one condition they share.
    let expand = app.prefix_arg();
    app.modal = None;
    match crate::jump_actions::section_for(tag) {
        Some(kind) => {
            // Through `with_outline` rather than `app.outline` directly:
            // expanding changes fold state, and fold state is only visible
            // once the rows are rebuilt, which needs the buffer's own
            // `Context`. `j` is status-buffer-only, so that is always
            // `Context::Status` here.
            app.with_outline(|outline, ctx| outline.jump_to_section(ctx, kind, expand));
            Ok(())
        }
        None => super::unhandled("jump", tag),
    }
}
